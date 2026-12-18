//! ACP köprüsü: ACP konuşan bir yapay zekâ istemcisini (örn. `opencode acp`, `gemini --acp`, `agy acp`)
//! başlatır, oturuma Vyra'nın MCP sunucusunu verir ve söylenen metni `session/prompt` ile iter.
pub mod claude;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot},
};

/// Arayüzün gösterebileceği ajan olayları.
#[derive(Debug, PartialEq)]
pub enum Update {
    /// Ajanın söylediği metin parçası.
    Text(String),
    /// Ajan bir araç çağırdı (başlık).
    Tool(String),
    /// Ajan düşünüyor.
    Thinking,
}

/// Kullanıcının seçebileceği model.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct ModelOpt {
    pub id: String,
    pub name: String,
    pub note: String,
    /// Gerçek model kimliği (rozet olarak gösterilir); bilinmiyorsa boş.
    pub model: String,
}

pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

pub struct Bridge {
    out: mpsc::UnboundedSender<String>,
    pending: Pending,
    next: AtomicU64,
    session_id: String,
    /// Ajanın bildirdiği modeller (`session/new` yanıtından); boş olabilir.
    pub models: Vec<ModelOpt>,
    pub current_model: Option<String>,
    _child: Child, // kill_on_drop
}

impl Bridge {
    /// `agent_cmd` örn. `["opencode", "acp"]`. Ajan başlatılır, `initialize` ve `session/new` yapılır.
    pub async fn start(
        agent_cmd: &[&str],
        cwd: &str,
        mcp: &McpServer,
    ) -> Result<(Bridge, mpsc::UnboundedReceiver<Update>)> {
        let (prog, args) = agent_cmd
            .split_first()
            .ok_or_else(|| anyhow!("boş komut"))?;
        let resolved = vyra_core::clients::which(prog)
            .unwrap_or_else(|| std::path::PathBuf::from(prog));
        let mut child = Command::new(resolved)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();

        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(line) = out_rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err()
                    || stdin.write_all(b"\n").await.is_err()
                {
                    break;
                }
            }
        });

        let pending: Pending = Default::default();
        let (utx, urx) = mpsc::unbounded_channel();
        {
            let (pending, out) = (pending.clone(), out.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    route(msg, &pending, &out, &utx);
                }
                pending.lock().unwrap().clear(); // ajan kapandı: bekleyenler hata alır
            });
        }

        let mut b = Bridge {
            out,
            pending,
            next: AtomicU64::new(1),
            session_id: String::new(),
            models: vec![],
            current_model: None,
            _child: child,
        };
        b.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        )
        .await?;
        let r = b
            .request(
                "session/new",
                json!({"cwd": cwd, "mcpServers": [{"name": mcp.name, "command": mcp.command, "args": mcp.args, "env": []}]}),
            )
            .await?;
        b.session_id = r["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow!("sessionId yok"))?
            .to_string();
        b.models = r["models"]["availableModels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                Some(ModelOpt {
                    id: m["modelId"].as_str()?.to_string(),
                    name: m["name"].as_str().unwrap_or_default().to_string(),
                    note: String::new(),
                    model: m["modelId"].as_str()?.to_string(),
                })
            })
            .collect();
        b.current_model = r["models"]["currentModelId"].as_str().map(String::from);
        Ok((b, urx))
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.out.send(
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        )?;
        let resp = rx.await.map_err(|_| anyhow!("ajan kapandı ({method})"))?;
        if let Some(e) = resp.get("error") {
            bail!("{method}: {e}");
        }
        Ok(resp["result"].clone())
    }

    /// Söylenen metni ajana verir; tur bitince durma nedenini döndürür (`end_turn`, `cancelled`...).
    pub async fn prompt(&self, text: &str) -> Result<String> {
        let r = self
            .request(
                "session/prompt",
                json!({"sessionId": self.session_id, "prompt": [{"type": "text", "text": text}]}),
            )
            .await?;
        Ok(r["stopReason"].as_str().unwrap_or("unknown").to_string())
    }

    /// Oturumun modelini değiştirir (ACP `session/set_model`).
    pub async fn set_model(&self, id: &str) -> Result<()> {
        self.request(
            "session/set_model",
            json!({"sessionId": self.session_id, "modelId": id}),
        )
        .await
        .map(|_| ())
    }

    /// Çalışan turu iptal eder; `prompt` `cancelled` ile döner.
    pub fn cancel(&self) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session_id}}).to_string());
    }
}

fn route(
    msg: Value,
    pending: &Pending,
    out: &mpsc::UnboundedSender<String>,
    updates: &mpsc::UnboundedSender<Update>,
) {
    match (msg.get("method").and_then(Value::as_str), msg.get("id")) {
        // ajandan istek
        (Some("session/request_permission"), Some(id)) => {
            // Vyra'nın kendi araçlarına izin ver: "allow" türlü ilk seçenek.
            let opts = msg["params"]["options"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            // Ekranı kullanan bir ses komutu dosya düzenleyemez, silemez, kabuk komutu çalıştıramaz.
            let risky = matches!(
                msg["params"]["toolCall"]["kind"].as_str(),
                Some("edit" | "delete" | "move" | "execute")
            );
            let want = if risky { "reject" } else { "allow" };
            let pick = opts
                .iter()
                .find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with(want)))
                .and_then(|o| o["optionId"].as_str().map(String::from));
            let outcome = match pick {
                Some(id) => json!({"outcome": "selected", "optionId": id}),
                None => json!({"outcome": "cancelled"}),
            };
            let _ = out.send(
                json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}}).to_string(),
            );
        }
        (Some(_), Some(id)) => {
            let _ = out.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "desteklenmiyor"}}).to_string());
        }
        // bildirim
        (Some("session/update"), None) => {
            let u = &msg["params"]["update"];
            match u["sessionUpdate"].as_str() {
                Some("agent_message_chunk") => {
                    if let Some(t) = u["content"]["text"].as_str() {
                        let _ = updates.send(Update::Text(t.into()));
                    }
                }
                Some("tool_call") => {
                    let _ =
                        updates.send(Update::Tool(u["title"].as_str().unwrap_or("araç").into()));
                }
                _ => {}
            }
        }
        // yanıt
        (None, Some(id)) => {
            if let Some(tx) = id.as_u64().and_then(|i| pending.lock().unwrap().remove(&i)) {
                let _ = tx.send(msg);
            }
        }
        _ => {}
    }
}

/// Seçilen istemciye göre ACP köprüsü veya Claude akışı.
pub enum Agent {
    Acp(Bridge),
    Claude(claude::ClaudeStream),
}

impl Agent {
    pub fn alive(&self) -> bool {
        match self {
            Agent::Acp(b) => !b.out.is_closed(),
            Agent::Claude(c) => c.alive(),
        }
    }

    pub async fn prompt(&self, text: &str) -> Result<String> {
        match self {
            Agent::Acp(b) => b.prompt(text).await,
            Agent::Claude(c) => c.prompt(text).await,
        }
    }

    pub fn cancel(&self) {
        match self {
            Agent::Acp(b) => b.cancel(),
            Agent::Claude(c) => c.cancel(),
        }
    }

    pub async fn set_model(&self, id: &str) -> Result<()> {
        match self {
            Agent::Acp(b) => b.set_model(id).await,
            Agent::Claude(c) => {
                c.set_model(id);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MOCK: &str = r#"
import sys, json
def send(o): print(json.dumps(o), flush=True)
for line in sys.stdin:
    m = json.loads(line)
    meth, i = m.get("method"), m.get("id")
    if meth == "initialize": send({"jsonrpc":"2.0","id":i,"result":{"protocolVersion":1,"agentCapabilities":{}}})
    elif meth == "session/new":
        srv = m["params"]["mcpServers"][0]["name"]
        send({"jsonrpc":"2.0","id":i,"result":{"sessionId":"s1"}})
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"mcp="+srv}}}})
    elif meth == "session/prompt":
        t = m["params"]["prompt"][0]["text"]
        if t == "uzun":
            pend = i   # iptal gelene kadar bekle
        else:
            send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","title":"observe"}}})
            send({"jsonrpc":"2.0","id":900,"method":"session/request_permission","params":{"options":[{"optionId":"r","kind":"reject_once"},{"optionId":"a","kind":"allow_once"}]}})
            pend = (i, t)
    elif meth == "session/cancel":
        send({"jsonrpc":"2.0","id":pend,"result":{"stopReason":"cancelled"}})
    elif i == 900:
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"secim="+m["result"]["outcome"]["optionId"]+" soz="+pend[1]}}}})
        send({"jsonrpc":"2.0","id":pend[0],"result":{"stopReason":"end_turn"}})
"#;

    async fn start() -> (Bridge, mpsc::UnboundedReceiver<Update>) {
        let mcp = McpServer {
            name: "vyra".into(),
            command: "/bin/vyra-mcp".into(),
            args: vec![],
        };
        Bridge::start(&["python3", "-I", "-c", MOCK], "/tmp", &mcp)
            .await
            .unwrap()
    }

    async fn next(rx: &mut mpsc::UnboundedReceiver<Update>) -> Update {
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn oturum_acar_mcp_verir_prompt_iter_ve_izni_onaylar() {
        let (b, mut rx) = start().await;
        assert_eq!(next(&mut rx).await, Update::Text("mcp=vyra".into()));
        assert_eq!(b.prompt("youtube'a aç").await.unwrap(), "end_turn");
        assert_eq!(next(&mut rx).await, Update::Tool("observe".into()));
        assert_eq!(
            next(&mut rx).await,
            Update::Text("secim=a soz=youtube'a aç".into())
        ); // reject değil allow seçildi
    }

    #[tokio::test]
    async fn cancel_calisan_turu_durdurur() {
        let (b, _rx) = start().await;
        let b = Arc::new(b);
        let b2 = b.clone();
        let t = tokio::spawn(async move { b2.prompt("uzun").await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        b.cancel();
        let r = tokio::time::timeout(Duration::from_secs(5), t)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(r, "cancelled");
    }

    #[tokio::test]
    async fn ajan_yoksa_baslatma_hata_verir() {
        let mcp = McpServer {
            name: "m".into(),
            command: "x".into(),
            args: vec![],
        };
        assert!(Bridge::start(&["vyra-yok-boyle-bir-ajan"], "/tmp", &mcp)
            .await
            .is_err());
    }
}
