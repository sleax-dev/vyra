//! Claude Code arka ucu: kullanıcının kendi `claude` komutu kalıcı akış kipinde (stream-json) çalışır.
//! Söz anında `user` mesajı olarak gider (`listen` döngüsü yok, boşta maliyet yok). Güvenlik: yalnız Vyra'nın
//! MCP araçları açık, yerleşik araçlar (Bash/Edit/Write...) kapalı, kullanıcı kancaları yüklenmez.
use crate::{ModelOpt, Update};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot},
};
use vyra_core::LockExt;

type Waiters = Arc<Mutex<VecDeque<oneshot::Sender<Result<String, String>>>>>;

pub struct ClaudeStream {
    out: mpsc::UnboundedSender<String>,
    waiters: Waiters,
    alive: Arc<AtomicBool>,
    seq: AtomicU64,
    _child: Child, // kill_on_drop
}

/// Claude Code'un `--model` takma adları ve bugün işaret ettikleri sürüm (haiku/sonnet/opus 2026-12-16'da
/// `claude -p --output-format json` çıktısındaki `modelUsage` ile doğrulandı; fable belgeden). Takma ad
/// CLI'da güncel sürüme gider, bu yüzden sürüm yalnız gösterim içindir, seçim hep takma adla yapılır.
pub fn models() -> Vec<ModelOpt> {
    [
        (
            "haiku",
            "Haiku 5.5",
            "claude-haiku-5-5",
            "En hızlı, ucuz: sesli komut için önerilir",
        ),
        ("sonnet", "Sonnet 5.5", "claude-sonnet-5-5", "Dengeli"),
        (
            "opus",
            "Opus 5.5",
            "claude-opus-5-5",
            "En güçlü, daha yavaş",
        ),
        (
            "fable",
            "Fable 5.2",
            "claude-fable-5-2",
            "Hesabına göre ek kullanım kredisi gerekebilir",
        ),
    ]
    .into_iter()
    .map(|(id, name, model, note)| ModelOpt {
        id: id.into(),
        name: name.into(),
        note: note.into(),
        model: model.into(),
    })
    .collect()
}

impl ClaudeStream {
    /// `mcp_json`: yalnız Vyra'yı tanımlayan yapılandırma dosyası. `system`: eklenecek sistem istemi.
    pub async fn start(
        work: &str,
        mcp_json: &str,
        model: &str,
        system: &str,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Update>)> {
        let claude_bin = vyra_core::clients::which("claude")
            .unwrap_or_else(|| std::path::PathBuf::from("claude"));
        let mut child = Command::new(claude_bin)
            .current_dir(work)
            .env("VYRA_INTERNAL", "1")
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--model",
                model,
                "--setting-sources",
                "",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--strict-mcp-config",
                "--mcp-config",
                mcp_json,
                "--tools",
                "",
                "--allowedTools",
                "mcp__vyra",
                "--disallowedTools",
                "mcp__vyra__listen,mcp__vyra__vyra_delegate,mcp__vyra__vyra_stop",
                "--system-prompt",
                system,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| anyhow!("claude başlatılamadı: {e}"))?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(l) = out_rx.recv().await {
                if stdin.write_all(l.as_bytes()).await.is_err()
                    || stdin.write_all(b"\n").await.is_err()
                {
                    break;
                }
            }
        });
        let waiters: Waiters = Default::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (utx, urx) = mpsc::unbounded_channel();
        let (w, a) = (waiters.clone(), alive.clone());
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    handle(&v, &w, &utx);
                }
            }
            a.store(false, Ordering::SeqCst);
            for s in w.lock_safe().drain(..) {
                let _ = s.send(Err("Claude Code kapandı".into()));
            }
        });
        Ok((
            Self {
                out,
                waiters,
                alive,
                seq: AtomicU64::new(1),
                _child: child,
            },
            urx,
        ))
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Turu bitirince durma nedenini döndürür (`end_turn`, `cancelled`).
    pub async fn prompt(&self, text: &str) -> Result<String> {
        if !self.alive() {
            return Err(anyhow!("Claude Code kapandı"));
        }
        let (tx, rx) = oneshot::channel();
        self.waiters.lock_safe().push_back(tx);
        self.out.send(
            json!({"type": "user", "message": {"role": "user", "content": text}}).to_string(),
        )?;
        rx.await
            .map_err(|_| anyhow!("Claude Code kapandı"))?
            .map_err(|e| anyhow!(e))
    }

    pub fn cancel(&self) {
        self.control("interrupt", json!({}));
    }

    pub fn set_model(&self, model: &str) {
        self.control("set_model", json!({"model": model}));
    }

    fn control(&self, subtype: &str, extra: Value) {
        let mut req = json!({"subtype": subtype});
        if let (Some(o), Some(e)) = (req.as_object_mut(), extra.as_object()) {
            o.extend(e.clone());
        }
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        let _ = self.out.send(
            json!({"type": "control_request", "request_id": format!("v{id}"), "request": req})
                .to_string(),
        );
    }
}

fn handle(v: &Value, waiters: &Waiters, upd: &mpsc::UnboundedSender<Update>) {
    match v["type"].as_str() {
        Some("assistant") => {
            for c in v["message"]["content"].as_array().into_iter().flatten() {
                let u = match c["type"].as_str() {
                    Some("text") => c["text"].as_str().map(|t| Update::Text(t.to_string())),
                    Some("tool_use") => c["name"].as_str().map(|n| Update::Tool(n.to_string())),
                    Some("thinking") => Some(Update::Thinking),
                    _ => None,
                };
                if let Some(u) = u {
                    let _ = upd.send(u);
                }
            }
        }
        Some("result") => {
            let r = match v["subtype"].as_str() {
                Some("success") if v["is_error"].as_bool() != Some(true) => Ok("end_turn".into()),
                Some("error_during_execution") => Ok("cancelled".into()),
                _ => Err(v["result"]
                    .as_str()
                    .unwrap_or("Claude Code hata verdi")
                    .to_string()),
            };
            if let Some(w) = waiters.lock_safe().pop_front() {
                let _ = w.send(r);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(events: &[Value]) -> (Vec<Update>, Vec<Result<String, String>>) {
        let w: Waiters = Default::default();
        let mut rxs = vec![];
        for _ in 0..events.iter().filter(|e| e["type"] == "result").count() {
            let (tx, rx) = oneshot::channel();
            w.lock_safe().push_back(tx);
            rxs.push(rx);
        }
        let (tx, mut urx) = mpsc::unbounded_channel();
        events.iter().for_each(|e| handle(e, &w, &tx));
        let mut ups = vec![];
        while let Ok(u) = urx.try_recv() {
            ups.push(u);
        }
        (
            ups,
            rxs.into_iter().map(|mut r| r.try_recv().unwrap()).collect(),
        )
    }

    #[test]
    fn metin_arac_ve_dusunme_guncellemeye_cevrilir() {
        let (u, r) = run(&[
            json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"x"},{"type":"tool_use","name":"mcp__vyra__click"},{"type":"text","text":"Tamam"}]}}),
            json!({"type":"result","subtype":"success","is_error":false}),
        ]);
        assert!(matches!(&u[0], Update::Thinking));
        assert!(matches!(&u[1], Update::Tool(n) if n == "mcp__vyra__click"));
        assert!(matches!(&u[2], Update::Text(t) if t == "Tamam"));
        assert_eq!(r, vec![Ok("end_turn".to_string())]);
    }

    #[test]
    fn iptal_ve_hata_ayrisir_ve_sirayla_eslesir() {
        let (_, r) = run(&[
            json!({"type":"result","subtype":"error_during_execution"}),
            json!({"type":"result","subtype":"success","is_error":true,"result":"limit doldu"}),
            json!({"type":"result","subtype":"success","is_error":false}),
        ]);
        assert_eq!(r[0], Ok("cancelled".into()));
        assert_eq!(r[1], Err("limit doldu".into()));
        assert_eq!(r[2], Ok("end_turn".into()));
    }

    #[test]
    fn model_listesi_dort_takma_adi_icerir() {
        let ids: Vec<_> = models().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["haiku", "sonnet", "opus", "fable"]);
    }
}
