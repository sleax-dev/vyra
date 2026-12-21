//! `code` aracı: kullanıcının kayıtlı projesinde güçlü bir modelle kod görevi çalıştırır.
//! Güvenlik: yalnız kayıtlı klasörler, Claude'da `acceptEdits` (dosya düzenler); kabuk komutları yalnız
//! kullanıcı ayarda açtıysa; kullanıcı kancaları yüklenmez. Süre sınırı 20 dk; çağrı düşerse süreç ölür.
use std::{path::PathBuf, time::Duration};
use tokio::process::Command;
use vyra_core::settings::Settings;

#[derive(Debug)]
pub struct Plan {
    pub program: &'static str,
    pub args: Vec<String>,
    pub dir: PathBuf,
    pub model: String,
}

fn default_tier(level: &str) -> &'static str {
    match level {
        "medium" => "sonnet",
        "heavy" => "opus",
        _ => "haiku",
    }
}

/// Kademe → model. Elle modda hep kullanıcının kod kademesi; otomatikte ajanın istediği kademe
/// (yoksa orta). Kullanıcı kademeye model atamadıysa Claude için haiku/sonnet/opus, diğerlerinde
/// istemcinin kendi varsayılanı (boş model).
pub fn pick_model(s: &Settings, asked: Option<&str>, claude: bool) -> (String, &'static str) {
    let level = if s.routing == "manual" {
        s.code_tier.as_str()
    } else {
        asked.unwrap_or("medium")
    };
    let level = match level {
        "light" => "light",
        "heavy" => "heavy",
        _ => "medium",
    };
    let m = s.tiers.get(level).cloned().unwrap_or_else(|| {
        if claude {
            default_tier(level).into()
        } else {
            String::new()
        }
    });
    (m, level)
}

pub fn plan(s: &Settings, project: &str, task: &str, level: Option<&str>) -> Result<Plan, String> {
    let p = s.project(project).ok_or_else(|| {
        let names: Vec<_> = s.projects.iter().map(|p| p.name.as_str()).collect();
        if names.is_empty() {
            "Kayıtlı proje yok: Vyra ayarlarından bir proje klasörü ekle.".to_string()
        } else {
            format!(
                "'{project}' kayıtlı değil. Kayıtlı projeler: {}",
                names.join(", ")
            )
        }
    })?;
    let dir = std::fs::canonicalize(&p.path).map_err(|e| format!("{}: {e}", p.path))?;
    if !dir.is_dir() {
        return Err(format!("{} bir klasör değil", dir.display()));
    }
    let cid = s.client.as_deref().unwrap_or("claude");
    let (model, _) = pick_model(s, level, cid == "claude");
    let (program, args) = match cid {
        "antigravity" => {
            let mut a = vec![
                "-p".into(),
                task.to_string(),
                "--mode".into(),
                "accept-edits".into(),
            ];
            if !model.is_empty() {
                a.extend(["--model".into(), model.clone()]);
            }
            ("agy", a)
        }
        "gemini" => {
            let mut a = vec!["-p".into(), task.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("gemini", a)
        }
        "opencode" => {
            let mut a = vec!["run".into(), task.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("opencode", a)
        }
        "qwen" => {
            let mut a = vec!["-p".into(), task.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("qwen", a)
        }
        _ => {
            let tools = if s.allow_commands {
                "Read Edit Write Glob Grep Bash"
            } else {
                "Read Edit Write Glob Grep"
            };
            let a = [
                "-p",
                task,
                "--model",
                &model,
                "--permission-mode",
                "acceptEdits",
                "--setting-sources",
                "project",
                "--strict-mcp-config",
                "--tools",
                tools,
                "--allowedTools",
                tools,
                "--output-format",
                "json",
            ];
            ("claude", a.iter().map(|x| x.to_string()).collect())
        }
    };
    Ok(Plan {
        program,
        args,
        dir,
        model,
    })
}

static CONSULTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Üst kademeye danışma: araçsız, tek atımlık soru (limit dostu). Oturum başına sınırlı.
pub fn consult_plan(s: &Settings, level: &str, question: &str) -> Result<Plan, String> {
    if s.routing == "manual" {
        return Err("Danışma kapalı (elle model modu)".into());
    }
    let n = CONSULTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if n >= s.max_consults {
        return Err(format!(
            "Danışma sınırına ulaşıldı ({} kez); kullanıcının limitini korumak için kendin karar ver",
            s.max_consults
        ));
    }
    let cid = s.client.as_deref().unwrap_or("claude");
    let level = if level == "heavy" { "heavy" } else { "medium" };
    let (model, _) = pick_model(
        &Settings {
            routing: "auto".into(),
            ..s.clone()
        },
        Some(level),
        cid == "claude",
    );
    let dir = vyra_core::ipc::data_dir().join("workspace");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (program, args) = match cid {
        "antigravity" => {
            let mut a = vec!["-p".to_string(), question.to_string()];
            if !model.is_empty() {
                a.extend(["--model".into(), model.clone()]);
            }
            ("agy", a)
        }
        "gemini" => {
            let mut a = vec!["-p".to_string(), question.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("gemini", a)
        }
        "opencode" => {
            let mut a = vec!["run".to_string(), question.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("opencode", a)
        }
        "qwen" => {
            let mut a = vec!["-p".to_string(), question.to_string()];
            if !model.is_empty() {
                a.extend(["-m".into(), model.clone()]);
            }
            ("qwen", a)
        }
        _ => {
            let a = [
                "-p",
                question,
                "--model",
                &model,
                "--tools",
                "",
                "--setting-sources",
                "project",
                "--strict-mcp-config",
                "--output-format",
                "json",
            ];
            ("claude", a.iter().map(|x| x.to_string()).collect())
        }
    };
    Ok(Plan {
        program,
        args,
        dir,
        model,
    })
}

pub async fn run(pl: Plan) -> Result<String, String> {
    let mut cmd = Command::new(pl.program);
    cmd.args(&pl.args).current_dir(&pl.dir).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(20 * 60), cmd.output())
        .await
        .map_err(|_| "Kod görevi 20 dakikada bitmedi, durduruldu".to_string())?
        .map_err(|e| format!("{} çalıştırılamadı: {e}", pl.program))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if pl.program == "claude" {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            let r = v["result"].as_str().unwrap_or("").to_string();
            return if v["is_error"].as_bool() == Some(true) {
                Err(r)
            } else {
                Ok(r)
            };
        }
    }
    if out.status.success() {
        Ok(text.trim().to_string())
    } else {
        Err(format!(
            "{} hata verdi: {}",
            pl.program,
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyra_core::settings::Project;

    fn s() -> Settings {
        Settings {
            client: Some("claude".into()),
            projects: vec![Project {
                name: "Site".into(),
                path: std::env::temp_dir().display().to_string(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn yonlendirme_modlari() {
        let mut x = s();
        // atama yok: Claude varsayılanları
        assert_eq!(
            pick_model(&x, Some("light"), true),
            ("haiku".into(), "light")
        );
        assert_eq!(pick_model(&x, None, true), ("sonnet".into(), "medium"));
        x.tiers.heavy = Some("fable".into());
        assert_eq!(pick_model(&x, Some("heavy"), true).0, "fable");
        // elle mod: ajanın isteği yok sayılır
        x.routing = "manual".into();
        x.code_tier = "heavy".into();
        assert_eq!(pick_model(&x, Some("light"), true).0, "fable");
        // Claude dışı: atama yoksa istemcinin varsayılanı (boş)
        assert_eq!(pick_model(&Settings::default(), Some("heavy"), false).0, "");
    }

    #[test]
    fn danisma_siniri_ve_elle_mod() {
        let mut x = s();
        x.routing = "manual".into();
        assert!(consult_plan(&x, "medium", "q").is_err());
        x.routing = "auto".into();
        x.max_consults = 1000;
        let p = consult_plan(&x, "heavy", "soru").unwrap();
        assert_eq!(p.model, "opus");
        assert!(p.args.iter().any(|a| a == "--tools"));
    }

    #[test]
    fn kayitsiz_proje_reddedilir_komut_izni_araclari_belirler() {
        let mut x = s();
        assert!(plan(&x, "baska", "t", None).unwrap_err().contains("Site"));
        let p = plan(&x, "site", "görev", None).unwrap();
        assert!(!p.args.iter().any(|a| a.contains("Bash")));
        x.allow_commands = true;
        assert!(plan(&x, "site", "görev", None)
            .unwrap()
            .args
            .iter()
            .any(|a| a.contains("Bash")));
    }

    #[test]
    fn antigravity_kendi_komutunu_kullanir() {
        let mut x = s();
        x.client = Some("antigravity".into());
        x.tiers.medium = Some("gemini-4-neon-high".into());
        let p = plan(&x, "site", "görev", None).unwrap();
        assert_eq!(p.program, "agy");
        assert!(p.args.contains(&"accept-edits".to_string()));

        x.client = Some("gemini".into());
        assert_eq!(plan(&x, "site", "görev", None).unwrap().program, "gemini");
        x.client = Some("opencode".into());
        let op = plan(&x, "site", "görev", None).unwrap();
        assert_eq!(op.program, "opencode");
        assert_eq!(op.args[0], "run");
        x.client = Some("qwen".into());
        assert_eq!(plan(&x, "site", "görev", None).unwrap().program, "qwen");
    }
}
