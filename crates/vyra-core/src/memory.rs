//! Kalıcı kullanıcı, bilgisayar takma adı, prosedür ve ses tanıma sözlüğü hafızası.
//! Yalnız bu bilgisayarda `~/.local/share/vyra/memory.json` dosyasında atomik olarak saklanır;
//! hiçbir dış sunucuya gönderilmez.
use crate::ipc::data_dir;
use crate::launch::fold;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const MAX_FACTS: usize = 120;
const MAX_PROCEDURES: usize = 60;
const MAX_VOCAB: usize = 80;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Memory {
    /// Kullanıcı tercihleri, kişiler, uygulama takma adları, bilgisayar olguları.
    pub facts: Vec<Fact>,
    /// Doğrulanmış çok adımlı iş akışları (prosedürel hafıza).
    pub procedures: Vec<Procedure>,
    /// Kişisel ses tanıma sözlüğü (özel uygulama adları, kişi adları, teknik terimler).
    pub vocab: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fact {
    /// "preference" | "contact" | "alias" | "app" | "fact"
    pub kind: String,
    /// Kısa benzersiz anahtar (aynı anahtar güncellenir, çoğalmaz).
    pub key: String,
    /// Somut bilgi.
    pub value: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Procedure {
    pub app: String,
    pub task: String,
    pub steps: String,
    #[serde(default)]
    pub updated_at: String,
}

pub fn path() -> PathBuf {
    data_dir().join("memory.json")
}

/// Şifre/parola/API anahtarı gibi gizli bilgilerin hafızaya yazılmasını engeller.
fn looks_secret(key: &str, value: &str) -> bool {
    let k = key.to_lowercase();
    let v = value.to_lowercase();
    const SECRET_KEYS: &[&str] = &[
        "password",
        "passwd",
        "şifre",
        "sifre",
        "parola",
        "api_key",
        "apikey",
        "secret",
        "private_key",
        "credit_card",
        "kredi kart",
        "cvv",
        "pin kodu",
    ];
    if SECRET_KEYS.iter().any(|w| k.contains(w)) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "sk-", "sk_", "ghp_", "gho_", "glpat-", "xoxb-", "xoxp-", "aiza",
    ];
    PREFIXES.iter().any(|p| v.contains(p))
}

fn now_date() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

impl Memory {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = p.with_extension(format!("json.tmp.{}", std::process::id()));
        std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }

    /// Yeni olgu/tercih/kişi/takma ad kaydeder (aynı anahtar varsa günceller).
    pub fn remember_fact(&mut self, kind: &str, key: &str, value: &str) -> Result<String, String> {
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.is_empty() {
            return Err("anahtar ve değer boş olamaz".into());
        }
        if looks_secret(key, value) {
            return Err("güvenlik gereği parola/gizli anahtar hafızaya kaydedilmez".into());
        }
        let kind = match kind.trim().to_lowercase().as_str() {
            "preference" | "tercih" => "preference",
            "contact" | "kişi" | "kisi" => "contact",
            "alias" | "takma_ad" | "takmaad" => "alias",
            "app" | "uygulama" => "app",
            _ => "fact",
        }
        .to_string();
        let fk = fold(key);
        let ts = now_date();
        if let Some(existing) = self.facts.iter_mut().find(|f| fold(&f.key) == fk) {
            existing.kind = kind.clone();
            existing.key = key.to_string();
            existing.value = value.to_string();
            existing.updated_at = ts;
        } else {
            self.facts.push(Fact {
                kind: kind.clone(),
                key: key.to_string(),
                value: value.to_string(),
                updated_at: ts,
            });
            if self.facts.len() > MAX_FACTS {
                let drop_n = self.facts.len() - MAX_FACTS;
                self.facts.drain(0..drop_n);
            }
        }
        // Kişi/uygulama/takma adlarda yalnız kısa özel adları (≤2 kelime) yerel ses sözlüğüne ekle.
        if matches!(kind.as_str(), "contact" | "alias" | "app") {
            let short = |s: &str| s.split_whitespace().count() <= 2 && s.chars().count() <= 22;
            if short(value) {
                let _ = self.add_vocab_terms(&[value]);
            }
            if kind == "contact" && short(key) {
                let _ = self.add_vocab_terms(&[key]);
            }
        }
        Ok(format!("kaydedildi [{kind}]: {key} = {value}"))
    }

    /// Doğrulanmış çok adımlı iş akışını kaydeder (prosedürel hafıza).
    pub fn remember_procedure(
        &mut self,
        app: &str,
        task: &str,
        steps: &str,
    ) -> Result<String, String> {
        let (app, task, steps) = (app.trim(), task.trim(), steps.trim());
        if app.is_empty() || task.is_empty() || steps.is_empty() {
            return Err("uygulama, görev ve adımlar boş olamaz".into());
        }
        let (fa, ft) = (fold(app), fold(task));
        let ts = now_date();
        if let Some(p) = self
            .procedures
            .iter_mut()
            .find(|p| fold(&p.app) == fa && fold(&p.task) == ft)
        {
            p.steps = steps.to_string();
            p.updated_at = ts;
        } else {
            self.procedures.push(Procedure {
                app: app.to_string(),
                task: task.to_string(),
                steps: steps.to_string(),
                updated_at: ts,
            });
            if self.procedures.len() > MAX_PROCEDURES {
                let drop_n = self.procedures.len() - MAX_PROCEDURES;
                self.procedures.drain(0..drop_n);
            }
        }
        Ok(format!("iş akışı kaydedildi: [{app}] {task}"))
    }

    /// Kişisel Whisper ses tanıma sözlüğüne terim ekler (virgül veya satır sonuyla ayrılmış olabilir).
    pub fn add_vocab_terms(&mut self, inputs: &[&str]) -> usize {
        let mut added = 0;
        for raw in inputs {
            for part in raw.split([',', ';', '\n']) {
                let term = part.trim();
                let chars = term.chars().count();
                if !(2..=28).contains(&chars) || term.split_whitespace().count() > 3 {
                    continue;
                }
                if looks_secret(term, term) {
                    continue;
                }
                let f = fold(term);
                if f.len() < 2 {
                    continue;
                }
                if !self.vocab.iter().any(|v| fold(v) == f) {
                    self.vocab.push(term.to_string());
                    added += 1;
                }
            }
        }
        if self.vocab.len() > MAX_VOCAB {
            let drop_n = self.vocab.len() - MAX_VOCAB;
            self.vocab.drain(0..drop_n);
        }
        added
    }

    /// Sorguyla eşleşen olgu, prosedür veya sözlük terimlerini siler.
    pub fn forget(&mut self, query: &str) -> usize {
        let fq = fold(query);
        if fq.len() < 2 {
            return 0;
        }
        let before = self.facts.len() + self.procedures.len() + self.vocab.len();
        self.facts
            .retain(|f| !fold(&f.key).contains(&fq) && !fold(&f.value).contains(&fq));
        self.procedures
            .retain(|p| !fold(&p.app).contains(&fq) && !fold(&p.task).contains(&fq));
        self.vocab.retain(|v| !fold(v).contains(&fq));
        before - (self.facts.len() + self.procedures.len() + self.vocab.len())
    }

    /// Uygulama takma adını çözer: örn. "hayvan simgeli uygulama" → "Herdr".
    pub fn resolve_alias(&self, query: &str) -> Option<String> {
        let fq = fold(query);
        if fq.len() < 2 {
            return None;
        }
        for f in &self.facts {
            if f.kind != "alias" && f.kind != "app" {
                continue;
            }
            let fk = fold(&f.key);
            if fk == fq || (fk.len() >= 4 && (fq.contains(&fk) || fk.contains(&fq))) {
                return Some(f.value.clone());
            }
        }
        None
    }

    /// Whisper `initial_prompt` için kişisel sözlük terimleri (en yeni ve kısa terimler önde).
    pub fn vocab_terms(&self, limit: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut push_clean = |s: &str| {
            if out.len() >= limit {
                return;
            }
            let t = s.trim();
            if t.chars().count() < 2 || t.chars().count() > 24 || t.split_whitespace().count() > 2 {
                return;
            }
            let f = fold(t);
            if f.len() >= 2 && seen.insert(f) {
                out.push(t.to_string());
            }
        };
        for v in self.vocab.iter().rev() {
            push_clean(v);
        }
        for f in self.facts.iter().rev() {
            if matches!(f.kind.as_str(), "contact" | "app" | "alias") {
                push_clean(&f.value);
                push_clean(&f.key);
            }
        }
        out
    }

    /// Sistem istemine eklenecek ultra-kompakt hafıza özeti (sabit tavan: limit asla şişmez).
    /// Ses sözlüğü Whisper'a doğrudan yerel geçer, LLM istemine eklenip jeton harcamaz.
    pub fn prompt_summary(&self, max_chars: usize) -> String {
        if self.facts.is_empty() && self.procedures.is_empty() {
            return String::new();
        }
        let mut lines = vec!["[Memory]".to_string()];
        for f in self.facts.iter().rev().take(12) {
            lines.push(format!("- {}: {}", f.key, f.value));
        }
        for p in self.procedures.iter().rev().take(5) {
            lines.push(format!("- [{}/{}] {}", p.app, p.task, p.steps));
        }
        let joined = lines.join("\n");
        if joined.chars().count() <= max_chars {
            joined
        } else {
            let mut cut: String = joined.chars().take(max_chars.saturating_sub(1)).collect();
            cut.push('…');
            cut
        }
    }

    /// Araç çıktısı için insan okunur liste/arama.
    pub fn format_list(&self, query: Option<&str>) -> String {
        let fq = query.map(fold).filter(|s| s.len() >= 2);
        let mut out = Vec::new();
        for f in &self.facts {
            if fq.as_ref().is_none_or(|q| {
                fold(&f.key).contains(q) || fold(&f.value).contains(q) || fold(&f.kind).contains(q)
            }) {
                out.push(format!(
                    "- [{}] {} = {} ({})",
                    f.kind, f.key, f.value, f.updated_at
                ));
            }
        }
        for p in &self.procedures {
            if fq.as_ref().is_none_or(|q| {
                fold(&p.app).contains(q) || fold(&p.task).contains(q) || fold(&p.steps).contains(q)
            }) {
                out.push(format!(
                    "- [akış/{}] {}: {} ({})",
                    p.app, p.task, p.steps, p.updated_at
                ));
            }
        }
        if !self.vocab.is_empty() {
            let vs: Vec<&String> = self
                .vocab
                .iter()
                .filter(|v| fq.as_ref().is_none_or(|q| fold(v).contains(q)))
                .collect();
            if !vs.is_empty() {
                out.push(format!(
                    "- [ses sözlüğü]: {}",
                    vs.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
        }
        if out.is_empty() {
            "(kayıtlı hafıza girdisi yok)".into()
        } else {
            out.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hafiza_ekle_guncelle_takma_ad_ve_sil() {
        let mut m = Memory::default();
        assert!(m
            .remember_fact("alias", "hayvan simgeli uygulama", "Herdr")
            .is_ok());
        assert!(m
            .remember_fact("contact", "Furkan", "Discord ve WhatsApp arkadaşı")
            .is_ok());
        // Aynı anahtar güncellenir, çoğalmaz.
        assert!(m
            .remember_fact("alias", "hayvan simgeli uygulama", "Herdr")
            .is_ok());
        assert_eq!(m.facts.len(), 2);
        assert_eq!(
            m.resolve_alias("hayvan simgeli uygulama").as_deref(),
            Some("Herdr")
        );
        assert!(m.vocab_terms(10).iter().any(|v| v == "Herdr"));
        assert!(m.vocab_terms(10).iter().any(|v| v == "Furkan"));
        // Parola/API anahtarı reddedilir.
        assert!(m.remember_fact("fact", "wifi şifre", "123456").is_err());
        assert!(m
            .remember_fact("fact", "openai", "sk-live-secret123")
            .is_err());
        // Prosedür ve unutma:
        assert!(m
            .remember_procedure(
                "Discord",
                "kişiye mesaj at",
                "focus_window + ctrl+k + type_text"
            )
            .is_ok());
        assert!(m.prompt_summary(1000).contains("Herdr"));
        assert!(m.forget("Furkan") >= 1);
        assert_eq!(m.facts.len(), 1);
    }
}
