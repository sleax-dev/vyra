//! `vyra-mcp connect|disconnect <istemci> [--yes]`: Vyra'yı bir yapay zekâ istemcisinin MCP listesine ekler/çıkarır.
//! Varsayılan yalnız planı gösterir; `--yes` ile uygular. Düz JSON dosyalarında önce yedek alınır ve yalnız
//! `vyra` anahtarına dokunulur (`vyra_setup::install`); Claude Code'un dosyası çalışırken yeniden yazıldığı için
//! onun kendi `claude mcp` komutu kullanılır.
use std::path::{Path, PathBuf};
use vyra_setup::install::{self, Style};

pub const USAGE: &str = "kullanım: vyra-mcp connect|disconnect <gemini|qwen|opencode|cursor|claude> [--yes]\n       vyra-mcp connect --list\n(--yes olmadan yalnız ne yapılacağı gösterilir)";

enum Target {
    Json(PathBuf, Style),
    ClaudeCli,
}

/// İstemci → yapılandırma hedefi. `home` verilir ki test gerçek dizine dokunmasın.
fn target(client: &str, home: &Path) -> Option<Target> {
    let json = |p: &str, s| Some(Target::Json(home.join(p), s));
    match client {
        "gemini" => json(".gemini/settings.json", Style::McpServers),
        "qwen" => json(".qwen/settings.json", Style::McpServers),
        "cursor" => json(".cursor/mcp.json", Style::McpServers),
        "opencode" => json(".config/opencode/opencode.json", Style::Opencode),
        "claude" => Some(Target::ClaudeCli),
        _ => None,
    }
}

const CLIENTS: [&str; 5] = ["gemini", "qwen", "opencode", "cursor", "claude"];

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn claude(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("claude")
        .args(args)
        .output()
        .map_err(|e| {
            format!("`claude` çalıştırılamadı ({e}); Claude Code kurulu ve PATH'te mi?")
        })?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Çıkış kodu: 0 tamam, 1 hata, 2 kullanım.
pub fn run(args: &[String]) -> i32 {
    let connect = args.first().map(String::as_str) == Some("connect");
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    if connect && rest == ["--list"] {
        println!("{}", CLIENTS.join("\n"));
        return 0;
    }
    let yes = rest.contains(&"--yes");
    let names: Vec<&&str> = rest.iter().filter(|a| !a.starts_with("--")).collect();
    let [client] = names[..] else {
        eprintln!("{USAGE}");
        return 2;
    };
    let Some(home) = home() else {
        eprintln!("HOME bulunamadı");
        return 1;
    };
    let Some(t) = target(client, &home) else {
        eprintln!("bilinmeyen istemci: {client}\n{USAGE}");
        return 2;
    };
    let exe = match std::env::current_exe().and_then(|p| p.canonicalize()) {
        Ok(p) => p.display().to_string(),
        Err(e) => {
            eprintln!("vyra-mcp yolu bulunamadı: {e}");
            return 1;
        }
    };
    match go(connect, yes, t, &exe) {
        Ok(m) => {
            println!("{m}");
            0
        }
        Err(e) => {
            eprintln!("hata: {e}");
            1
        }
    }
}

fn go(connect: bool, yes: bool, t: Target, exe: &str) -> Result<String, String> {
    let verb = if connect {
        "eklenecek"
    } else {
        "çıkarılacak"
    };
    match t {
        Target::ClaudeCli => {
            if !yes {
                return Ok(format!(
                    "Claude Code kullanıcı yapılandırmasından `vyra` {verb} (`claude mcp {} ...`). Uygulamak için --yes ekle.",
                    if connect { "add" } else { "remove" }
                ));
            }
            if connect {
                claude(&["mcp", "add", "--scope", "user", "vyra", "--", exe])?;
                Ok("Claude Code'a eklendi (kullanıcı kapsamı).".into())
            } else {
                claude(&["mcp", "remove", "--scope", "user", "vyra"])?;
                Ok("Claude Code'dan çıkarıldı.".into())
            }
        }
        Target::Json(path, style) => {
            if connect {
                let plan = install::plan(&path, style, exe).map_err(|e| e.to_string())?;
                if plan.unchanged {
                    return Ok(format!(
                        "{}: `vyra` zaten ekli, değişiklik yok.",
                        path.display()
                    ));
                }
                if !yes {
                    return Ok(format!(
                        "{} dosyasına şu `vyra` girişi {verb}:\n{}\nUygulamak için --yes ekle (önce yedek alınır).",
                        path.display(),
                        serde_json::to_string_pretty(&plan.entry).unwrap_or_default()
                    ));
                }
                let backup = install::apply(&plan).map_err(|e| e.to_string())?;
                Ok(format!(
                    "{} güncellendi{}.",
                    path.display(),
                    backup
                        .map(|b| format!(" (yedek: {})", b.display()))
                        .unwrap_or_default()
                ))
            } else if !yes {
                Ok(format!(
                    "{} dosyasından `vyra` girişi {verb}. Uygulamak için --yes ekle.",
                    path.display()
                ))
            } else if install::remove(&path, style).map_err(|e| e.to_string())? {
                Ok(format!(
                    "{} dosyasından `vyra` çıkarıldı (yedek alındı).",
                    path.display()
                ))
            } else {
                Ok(format!(
                    "{}: `vyra` girişi yoktu, değişiklik yok.",
                    path.display()
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hedef_yollari_ev_dizinine_gore() {
        let h = Path::new("/h");
        let p = |c| match target(c, h) {
            Some(Target::Json(p, _)) => p,
            _ => panic!("{c} json hedefi olmalı"),
        };
        assert_eq!(p("gemini"), Path::new("/h/.gemini/settings.json"));
        assert_eq!(p("cursor"), Path::new("/h/.cursor/mcp.json"));
        assert_eq!(
            p("opencode"),
            Path::new("/h/.config/opencode/opencode.json")
        );
        assert!(matches!(target("claude", h), Some(Target::ClaudeCli)));
        assert!(target("bilinmeyen", h).is_none());
        assert!(CLIENTS.iter().all(|c| target(c, h).is_some()));
    }

    #[test]
    fn plan_yalniz_gosterir_yes_yazar_ve_kaldirir() {
        let d = std::env::temp_dir().join(format!("vyra-connect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("s.json");
        let t = || Target::Json(f.clone(), Style::McpServers);
        let m = go(true, false, t(), "/bin/vyra-mcp").unwrap();
        assert!(
            m.contains("--yes") && !f.exists(),
            "--yes yokken dosya yazılmamalı"
        );
        go(true, true, t(), "/bin/vyra-mcp").unwrap();
        assert!(std::fs::read_to_string(&f)
            .unwrap()
            .contains("/bin/vyra-mcp"));
        assert!(go(true, true, t(), "/bin/vyra-mcp")
            .unwrap()
            .contains("zaten ekli"));
        assert!(go(false, true, t(), "/bin/vyra-mcp")
            .unwrap()
            .contains("çıkarıldı"));
        assert!(!std::fs::read_to_string(&f).unwrap().contains("vyra-mcp"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
