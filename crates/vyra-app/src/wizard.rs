//! Sihirbaz komutları: AI istemcilerini algılama, kurma, giriş, model listesi ve ajan çalışma klasörü.

use crate::installer;
use serde::Serialize;
use serde_json::json;
use tauri::Emitter;
use vyra_bridge::{claude, Bridge, McpServer, ModelOpt};
use vyra_core::clients::{self, Delivery};

#[derive(Serialize)]
pub(crate) struct ClientInfo {
    id: &'static str,
    name: &'static str,
    found: bool,
    path: Option<String>,
    delivery: &'static str,
    free_local: bool,
    tier_badge: &'static str,
    summary: &'static str,
    docs_url: &'static str,
    auto_install: bool,
}

/// Sihirbaz 1. adım: bilinen istemciler ve bulunanlar.
#[tauri::command]
pub(crate) fn detect_clients() -> Vec<ClientInfo> {
    clients::detect()
        .into_iter()
        .map(|(c, p)| ClientInfo {
            id: c.id,
            name: c.name,
            found: p.is_some(),
            path: p.map(|p| p.display().to_string()),
            delivery: match c.delivery {
                Delivery::Acp => "acp",
                Delivery::Stream => "stream",
            },
            free_local: c.free_local,
            tier_badge: c.tier_badge,
            summary: c.summary,
            docs_url: c.docs_url,
            auto_install: c.auto_install,
        })
        .collect()
}

/// Betikle kurulan istemciler için indirme + özet: **çalıştırmaz**; arayüz özeti gösterip onay alır.
#[tauri::command]
pub(crate) async fn install_prepare(
    client_id: String,
) -> Result<Option<installer::Prepared>, String> {
    clients::by_id(&client_id).ok_or("bilinmeyen istemci")?;
    tauri::async_runtime::spawn_blocking(move || installer::prepare(&installer::dir(), &client_id))
        .await
        .map_err(|e| e.to_string())?
}

/// Resmî yapay zekâ istemcisini kurar (Linux, macOS, Windows); kurulum sonrası anında algılar.
/// Betikle kurulanlar için `approved_sha`, kullanıcının onayladığı `install_prepare` özetidir.
#[tauri::command]
pub(crate) async fn install_client(
    client_id: String,
    approved_sha: Option<String>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let c = clients::by_id(&client_id).ok_or("bilinmeyen istemci")?;
    if clients::which(c.bin).is_some() {
        return Ok(format!("{} zaten kurulu.", c.name));
    }
    let _ = app.emit(
        "client-install-status",
        json!({"id": c.id, "msg": format!("{} resmî yükleyicisi indiriliyor…", c.name)}),
    );
    let id = c.id;
    let name = c.name;
    let bin = c.bin;
    let res = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        if installer::script(id).is_some() {
            let sha = approved_sha.ok_or("Yükleyiciyi çalıştırmadan önce özetini onaylamalısın.")?;
            return installer::run_approved(&installer::dir(), id, &sha);
        }
        #[cfg(not(windows))]
        let (prog, args): (&str, Vec<&str>) = match id {
            "gemini" => {
                if clients::which("npm").is_none() {
                    return Err("Gemini CLI için Node.js (npm) gerekir. İstersen Node.js kurmadan tek tıkla çalışan Google Antigravity'yi seçebilirsin.".into());
                }
                ("bash", vec!["-lc", "npm install -g @google/gemini-cli"])
            }
            "qwen" => {
                if clients::which("npm").is_none() {
                    return Err("Qwen Code için Node.js (npm) gerekir. Node.js kurduktan sonra tekrar dene veya Antigravity seç.".into());
                }
                ("bash", vec!["-lc", "npm install -g @qwen-code/qwen-code"])
            }
            _ => return Err("Bu istemci için otomatik kurulum yok.".into()),
        };

        #[cfg(windows)]
        let (prog, args): (&str, Vec<&str>) = match id {
            "opencode" => ("powershell", vec!["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "if (Get-Command winget -ErrorAction SilentlyContinue) { winget install --id Anomaly.OpenCode -e --accept-source-agreements --accept-package-agreements } else { npm install -g opencode-ai }"]),
            "gemini" => {
                if clients::which("npm").is_none() {
                    return Err("Gemini CLI için Node.js (npm) gerekir. İstersen Node.js kurmadan tek tıkla çalışan Google Antigravity'yi seçebilirsin.".into());
                }
                ("cmd", vec!["/C", "npm install -g @google/gemini-cli"])
            }
            "qwen" => {
                if clients::which("npm").is_none() {
                    return Err("Qwen Code için Node.js (npm) gerekir.".into());
                }
                ("cmd", vec!["/C", "npm install -g @qwen-code/qwen-code"])
            }
            _ => return Err("Bu istemci için otomatik kurulum yok.".into()),
        };

        let out = std::process::Command::new(prog)
            .args(&args)
            .output()
            .map_err(|e| format!("{name} kurulumu başlatılamadı: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let tail = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("kurulum tamamlanamadı");
            return Err(format!("{name} kurulamadı: {tail}"));
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?;
    res?;

    if clients::which(bin).is_some() {
        Ok(format!(
            "{name} kuruldu! Şimdi \"Hesap bağla\" ile tarayıcıdan giriş yapabilirsin."
        ))
    } else {
        Ok(format!(
            "{name} yüklendi. Algılanmazsa \"Yeniden tara\" düğmesine bas."
        ))
    }
}

/// Seçili yapay zekâ istemcisini kullanıcının yerel terminalinde başlatarak tarayıcıdan 1 tıkla giriş (Google / Claude) yaptırır.
#[tauri::command]
pub(crate) fn login_client(client_id: String) -> Result<String, String> {
    let c = clients::by_id(&client_id).ok_or("bilinmeyen istemci")?;
    let bin_path = clients::which(c.bin).ok_or_else(|| {
        format!(
            "{} henüz kurulu değil; önce \"Tek tıkla kur\" ile yükle.",
            c.name
        )
    })?;
    let bin_str = bin_path.display().to_string();

    #[cfg(target_os = "linux")]
    {
        let terms: &[(&str, &[&str])] = &[
            ("konsole", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("kitty", &[]),
            ("alacritty", &["-e"]),
            ("xfce4-terminal", &["-e"]),
            ("wezterm", &["start", "--"]),
            ("foot", &[]),
            ("xterm", &["-e"]),
        ];
        for (term, pre) in terms {
            if clients::which(term).is_some() {
                let mut cmd = std::process::Command::new(term);
                cmd.args(*pre).arg(&bin_str);
                if cmd.spawn().is_ok() {
                    return Ok(format!(
                        "{} giriş penceresi açıldı. Tarayıcıda hesabını onayladıktan sonra Vyra'ya dönebilirsin.",
                        c.name
                    ));
                }
            }
        }
        Err(format!(
            "Terminal açılamadı; terminalde `{}` yazıp giriş yapabilirsin.",
            c.bin
        ))
    }

    #[cfg(target_os = "macos")]
    {
        let esc = bin_str.replace('\\', "\\\\").replace('"', "\\\"");
        let script =
            format!("tell application \"Terminal\"\nactivate\ndo script \"{esc}\"\nend tell");
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .map_err(|e| format!("Terminal açılamadı: {e}"))?;
        Ok(format!(
            "{} giriş penceresi açıldı. Hesabını onaylayıp Vyra'ya dönebilirsin.",
            c.name
        ))
    }

    #[cfg(target_os = "windows")]
    {
        let ok = std::process::Command::new("wt")
            .arg(&bin_str)
            .spawn()
            .or_else(|_| {
                std::process::Command::new("cmd")
                    .args([
                        "/C",
                        "start",
                        "",
                        "powershell",
                        "-NoExit",
                        "-Command",
                        &format!("& '{bin_str}'"),
                    ])
                    .spawn()
            })
            .is_ok();
        if ok {
            return Ok(format!(
                "{} giriş penceresi açıldı. Tarayıcıda giriş yaptıktan sonra Vyra'ya dönebilirsin.",
                c.name
            ));
        }
        Err(format!(
            "Terminal açılamadı; PowerShell'de `{}` yazıp giriş yapabilirsin.",
            c.bin
        ))
    }
}

/// Yalnız doğrulanmış resmî rehber/kurulum sayfalarını varsayılan tarayıcıda açar.
#[tauri::command]
pub(crate) fn open_url(url: String) -> Result<(), String> {
    const ALLOWED: &[&str] = &[
        "https://antigravity.google",
        "https://claude.ai",
        "https://code.claude.com",
        "https://github.com/google-gemini/gemini-cli",
        "https://opencode.ai",
        "https://block.github.io/goose",
        "https://github.com/QwenLM/qwen-code",
        "https://ollama.com",
        "https://nodejs.org",
        "https://github.com/sleax-dev/vyra",
    ];
    let u = url.trim();
    if !ALLOWED.iter().any(|p| u.starts_with(p)) {
        return Err("yalnız resmî rehber bağlantıları açılabilir".into());
    }
    #[cfg(target_os = "linux")]
    std::process::Command::new("xdg-open")
        .arg(u)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(u)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    std::process::Command::new("cmd")
        .args(["/C", "start", "", u])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Serialize)]
pub(crate) struct ClientModels {
    models: Vec<ModelOpt>,
    current: Option<String>,
}

/// İstemcinin sunduğu modeller: Claude için sabit takma adlar, ACP istemcilerinde ajanın kendi listesi.
#[tauri::command]
pub(crate) async fn client_models(client_id: String) -> Result<ClientModels, String> {
    let c = clients::KNOWN
        .iter()
        .find(|c| c.id == client_id)
        .ok_or("bilinmeyen istemci")?;
    if c.delivery == Delivery::Stream {
        return Ok(ClientModels {
            models: claude::models(),
            current: None,
        });
    }
    let mcp = mcp_server()?;
    let (b, _rx) = Bridge::start(c.acp, &workspace()?.display().to_string(), &mcp)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ClientModels {
        models: b.models.clone(),
        current: b.current_model.clone(),
    })
}

/// Ajanın çalışma klasörü: boş, Vyra'ya özel (kullanıcının dosyalarından ayrı).
#[tauri::command]
pub(crate) fn workspace_path() -> Result<String, String> {
    workspace().map(|p| p.display().to_string())
}

pub(crate) fn workspace() -> Result<std::path::PathBuf, String> {
    let w = vyra_core::ipc::data_dir().join("workspace");
    std::fs::create_dir_all(&w).map_err(|e| e.to_string())?;
    Ok(w)
}

pub(crate) fn mcp_path() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = if cfg!(windows) {
        "vyra-mcp.exe"
    } else {
        "vyra-mcp"
    };
    let p = exe.parent().ok_or("exe yolu yok")?.join(name);
    if !p.is_file() {
        return Err(format!("{} bulunamadı", p.display()));
    }
    Ok(p.display().to_string())
}

pub(crate) fn mcp_server() -> Result<McpServer, String> {
    Ok(McpServer {
        name: "vyra".into(),
        command: mcp_path()?,
        args: vec!["--internal".into()],
    })
}

#[derive(Serialize)]
pub(crate) struct McpIntegration {
    id: &'static str,
    name: &'static str,
    installed: bool,
    connected: bool,
}

fn user_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
}

fn json_has_vyra(path: &std::path::Path, key: &str) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    v.get(key)
        .and_then(|o| o.as_object())
        .is_some_and(|m| m.contains_key("vyra"))
}

struct McpSpec {
    id: &'static str,
    name: &'static str,
    bin: &'static str,
    cfg: Option<(&'static str, &'static str)>,
}

/// Ayarlar > Yapay zekâ: diğer AI istemcilerinin `vyra` MCP köprüsü bağlantı durumu.
#[tauri::command]
pub(crate) fn mcp_integrations() -> Vec<McpIntegration> {
    let home = user_home();
    const SPECS: &[McpSpec] = &[
        McpSpec {
            id: "antigravity",
            name: "Antigravity",
            bin: "agy",
            cfg: Some((".gemini/config/mcp_config.json", "mcpServers")),
        },
        McpSpec {
            id: "claude",
            name: "Claude Code",
            bin: "claude",
            cfg: None,
        },
        McpSpec {
            id: "cursor",
            name: "Cursor",
            bin: "cursor",
            cfg: Some((".cursor/mcp.json", "mcpServers")),
        },
        McpSpec {
            id: "gemini",
            name: "Gemini CLI",
            bin: "gemini",
            cfg: Some((".gemini/settings.json", "mcpServers")),
        },
        McpSpec {
            id: "opencode",
            name: "opencode",
            bin: "opencode",
            cfg: Some((".config/opencode/opencode.json", "mcp")),
        },
        McpSpec {
            id: "qwen",
            name: "Qwen Code",
            bin: "qwen",
            cfg: Some((".qwen/settings.json", "mcpServers")),
        },
    ];
    SPECS
        .iter()
        .map(|s| {
            let installed = clients::which(s.bin).is_some()
                || s.cfg
                    .and_then(|(rel, _)| home.as_ref().map(|h| h.join(rel).is_file()))
                    .unwrap_or(false);
            let connected = match (s.id, s.cfg, home.as_ref()) {
                ("claude", _, Some(h)) => json_has_vyra(&h.join(".claude.json"), "mcpServers"),
                (_, Some((rel, key)), Some(h)) => json_has_vyra(&h.join(rel), key),
                _ => false,
            };
            McpIntegration {
                id: s.id,
                name: s.name,
                installed,
                connected,
            }
        })
        .collect()
}

/// Ayarlar'dan tek tıkla `vyra-mcp connect|disconnect <client|all> --yes` çalıştırır.
#[tauri::command]
pub(crate) async fn toggle_mcp_integration(
    client_id: String,
    connect: bool,
) -> Result<String, String> {
    const ALLOWED: &[&str] = &[
        "antigravity",
        "claude",
        "cursor",
        "gemini",
        "opencode",
        "qwen",
        "all",
    ];
    if !ALLOWED.contains(&client_id.as_str()) {
        return Err("bilinmeyen istemci".into());
    }
    let bin = mcp_path()?;
    let verb = if connect { "connect" } else { "disconnect" };
    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new(&bin)
            .args([verb, &client_id, "--yes"])
            .output()
            .map_err(|e| format!("vyra-mcp çalıştırılamadı: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if out.status.success() {
            Ok(if !stdout.is_empty() {
                stdout
            } else {
                "Güncellendi.".into()
            })
        } else {
            Err(if !stderr.is_empty() { stderr } else { stdout })
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::json_has_vyra;

    #[test]
    fn json_mcp_varlik_denetimi() {
        let d = std::env::temp_dir().join(format!("vyra-wiz-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("mcp.json");
        std::fs::write(
            &f,
            r#"{"mcpServers":{"desktop":{},"vyra":{"command":"x"}}}"#,
        )
        .unwrap();
        assert!(json_has_vyra(&f, "mcpServers"));
        assert!(!json_has_vyra(&f, "mcp"));
        std::fs::write(&f, r#"{"mcpServers":{"desktop":{}}}"#).unwrap();
        assert!(!json_has_vyra(&f, "mcpServers"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
