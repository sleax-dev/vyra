//! İstemcinin JSON yapılandırmasına `vyra` MCP girişini yazar: önce yedek, yalnız `vyra` anahtarı.
//! Yorumlu (JSONC) veya bozuk dosya reddedilir, kullanıcının dosyası asla ezilmez.
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug)]
pub enum Style {
    /// Gemini CLI ve Qwen Code: `{"mcpServers": {"vyra": {"command": ..., "args": [...]}}}`
    McpServers,
    /// opencode: `{"mcp": {"vyra": {"type": "local", "command": [...], "enabled": true}}}`
    Opencode,
}

impl Style {
    fn key(self) -> &'static str {
        match self {
            Style::McpServers => "mcpServers",
            Style::Opencode => "mcp",
        }
    }
    fn entry(self, command: &str) -> Value {
        match self {
            Style::McpServers => json!({"command": command, "args": []}),
            Style::Opencode => json!({"type": "local", "command": [command], "enabled": true}),
        }
    }
}

pub struct Plan {
    pub path: PathBuf,
    pub file_existed: bool,
    /// Yazılacak `vyra` girişi (arayüz bunu gösterir).
    pub entry: Value,
    /// Zaten aynı giriş varsa yazılacak bir şey yok.
    pub unchanged: bool,
    after: String,
}

fn load(path: &Path) -> Result<(Map<String, Value>, bool)> {
    match fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok((Map::new(), true)),
        Ok(s) => match serde_json::from_str::<Value>(&s) {
            Ok(Value::Object(m)) => Ok((m, true)),
            _ => bail!(
                "{} geçerli düz JSON değil (yorum içeriyor olabilir); dokunmadım, elle ekle",
                path.display()
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Map::new(), false)),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

pub fn plan(path: &Path, style: Style, command: &str) -> Result<Plan> {
    let (mut root, existed) = load(path)?;
    let entry = style.entry(command);
    let sect = root
        .entry(style.key())
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(sect) = sect else {
        bail!("`{}` bir nesne değil", style.key())
    };
    let unchanged = sect.get("vyra") == Some(&entry);
    sect.insert("vyra".into(), entry.clone());
    let after = serde_json::to_string_pretty(&Value::Object(root))? + "\n";
    Ok(Plan {
        path: path.into(),
        file_existed: existed,
        entry,
        unchanged,
        after,
    })
}

/// Planı uygular; dosya varsa yanına zaman damgalı yedek alır ve yedeğin yolunu döndürür.
pub fn apply(p: &Plan) -> Result<Option<PathBuf>> {
    if p.unchanged {
        return Ok(None);
    }
    let mut backup = None;
    if p.file_existed {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let b = PathBuf::from(format!("{}.vyra-yedek-{ts}", p.path.display()));
        fs::copy(&p.path, &b)?;
        backup = Some(b);
    } else if let Some(d) = p.path.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(&p.path, &p.after)?;
    Ok(backup)
}

/// Yalnız `vyra` girişini kaldırır (yedek alır). Dosya veya giriş yoksa `Ok(false)`.
pub fn remove(path: &Path, style: Style) -> Result<bool> {
    let (mut root, existed) = load(path)?;
    if !existed {
        return Ok(false);
    }
    let removed = match root.get_mut(style.key()) {
        Some(Value::Object(m)) => m.shift_remove("vyra").is_some(),
        _ => false,
    };
    if removed {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        fs::copy(path, format!("{}.vyra-yedek-{ts}", path.display()))?;
        fs::write(
            path,
            serde_json::to_string_pretty(&Value::Object(root))? + "\n",
        )?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dosya_yoksa_olusturur() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("alt/settings.json");
        let p = plan(&f, Style::McpServers, "/bin/vyra-mcp").unwrap();
        assert!(!p.file_existed);
        assert_eq!(apply(&p).unwrap(), None);
        let v: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["vyra"]["command"], "/bin/vyra-mcp");
    }

    #[test]
    fn baska_anahtarlari_ve_sirayi_korur_ve_yedek_alir() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("opencode.json");
        fs::write(
            &f,
            r#"{"theme":"x","mcp":{"baska":{"type":"local","command":["a"]}},"z":1}"#,
        )
        .unwrap();
        let p = plan(&f, Style::Opencode, "/bin/m").unwrap();
        let b = apply(&p).unwrap().expect("yedek");
        assert!(fs::read_to_string(b).unwrap().contains("\"theme\":\"x\""));
        let v: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["theme"], "x");
        assert_eq!(v["z"], 1);
        assert_eq!(v["mcp"]["baska"]["command"][0], "a");
        assert_eq!(v["mcp"]["vyra"]["command"][0], "/bin/m");
    }

    #[test]
    fn ayni_giris_varsa_degismez() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("s.json");
        apply(&plan(&f, Style::McpServers, "/m").unwrap()).unwrap();
        let p = plan(&f, Style::McpServers, "/m").unwrap();
        assert!(p.unchanged);
        assert_eq!(apply(&p).unwrap(), None);
    }

    #[test]
    fn yorumlu_veya_bozuk_dosya_reddedilir_ve_ezilmez() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("c.json");
        fs::write(&f, "{ // yorum\n}").unwrap();
        assert!(plan(&f, Style::McpServers, "/m").is_err());
        assert_eq!(fs::read_to_string(&f).unwrap(), "{ // yorum\n}");
    }

    #[test]
    fn kaldir_yalniz_vyrai_siler() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("s.json");
        fs::write(&f, r#"{"mcpServers":{"baska":{"command":"x"}}}"#).unwrap();
        apply(&plan(&f, Style::McpServers, "/m").unwrap()).unwrap();
        assert!(remove(&f, Style::McpServers).unwrap());
        let v: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert!(v["mcpServers"].get("vyra").is_none());
        assert_eq!(v["mcpServers"]["baska"]["command"], "x");
        assert!(!remove(&f, Style::McpServers).unwrap());
    }
}
