//! Çapraz platform sistem başlangıcında otomatik başlatma (Linux systemd/XDG, macOS LaunchAgent, Windows HKCU Run).
use std::path::PathBuf;

/// Şu an çalışan (veya kurulu) `vyra-app` ikili yolunu döndürür.
fn current_binary() -> PathBuf {
    if let Ok(p) = std::env::current_exe() {
        return p;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(h) = std::env::var_os("HOME") {
            return PathBuf::from(h).join(".local/share/vyra/bin/vyra-app");
        }
    }
    PathBuf::from("vyra-app")
}

/// Sistem başlangıcında otomatik başlatma şu an etkin mi?
pub fn is_enabled() -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Some(h) = std::env::var_os("HOME") {
            let home = PathBuf::from(h);
            let want_link =
                home.join(".config/systemd/user/graphical-session.target.wants/vyra.service");
            let xdg = home.join(".config/autostart/vyra.desktop");
            if want_link.exists() || xdg.exists() {
                return true;
            }
        }
        std::process::Command::new("systemctl")
            .args(["--user", "is-enabled", "vyra.service"])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| {
                PathBuf::from(h)
                    .join("Library/LaunchAgents/app.vyra.desktop.plist")
                    .exists()
            })
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Vyra",
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// systemd kullanıcı birimi. `VYRA_LOG` bilerek yok: o bayrak duyulan cümleleri stderr'e (yani journal'a) yazar ve
/// "Geçmişi temizle" onu silmez. Tanı için elle `VYRA_LOG=1 vyra-app` çalıştırılır.
#[cfg(target_os = "linux")]
fn systemd_unit(bin: &str) -> String {
    format!(
        "[Unit]\n\
         Description=Vyra (Local Voice AI Desktop Assistant)\n\
         After=graphical-session.target pipewire.service pipewire-pulse.service\n\
         PartOf=graphical-session.target\n\n\
         [Service]\n\
         Type=simple\n\
         ExecStart={bin}\n\
         Restart=on-failure\n\
         RestartSec=3\n\n\
         [Install]\n\
         WantedBy=graphical-session.target\n"
    )
}

/// Sistem başlangıcında otomatik başlatmayı açar veya kapatır (Linux, macOS, Windows).
pub fn set_enabled(enable: bool) -> Result<(), String> {
    let bin = current_binary();
    let bin_str = bin.display().to_string();

    #[cfg(target_os = "linux")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME ortam değişkeni yok")?;
        let unit_dir = home.join(".config/systemd/user");
        let unit_file = unit_dir.join("vyra.service");
        let xdg_dir = home.join(".config/autostart");
        let xdg_file = xdg_dir.join("vyra.desktop");

        let has_systemd = std::process::Command::new("systemctl")
            .args(["--user", "--version"])
            .output()
            .is_ok_and(|o| o.status.success());

        if enable {
            if has_systemd {
                std::fs::create_dir_all(&unit_dir).map_err(|e| e.to_string())?;
                let unit = systemd_unit(&bin_str);
                std::fs::write(&unit_file, unit).map_err(|e| e.to_string())?;
                let _ = std::process::Command::new("systemctl")
                    .args(["--user", "daemon-reload"])
                    .status();
                let _ = std::process::Command::new("systemctl")
                    .args(["--user", "enable", "vyra.service"])
                    .status();
                // systemd varken çift açılışı önlemek için XDG .desktop'u temizle
                let _ = std::fs::remove_file(&xdg_file);
            } else {
                std::fs::create_dir_all(&xdg_dir).map_err(|e| e.to_string())?;
                let desktop = format!(
                    "[Desktop Entry]\n\
                     Type=Application\n\
                     Name=Vyra\n\
                     Comment=Local voice AI desktop assistant\n\
                     Exec={bin_str}\n\
                     Icon=vyra\n\
                     Terminal=false\n\
                     X-GNOME-Autostart-enabled=true\n"
                );
                std::fs::write(&xdg_file, desktop).map_err(|e| e.to_string())?;
            }
        } else {
            if has_systemd {
                let _ = std::process::Command::new("systemctl")
                    .args(["--user", "disable", "vyra.service"])
                    .status();
            }
            let _ = std::fs::remove_file(&xdg_file);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME ortam değişkeni yok")?;
        let dir = home.join("Library/LaunchAgents");
        let plist = dir.join("app.vyra.desktop.plist");
        if enable {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let esc = bin_str
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let content = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>app.vyra.desktop</string>
  <key>ProgramArguments</key><array><string>{esc}</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><false/>
</dict>
</plist>
"#
            );
            std::fs::write(&plist, content).map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&plist);
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        if enable {
            let quoted = format!("\"{bin_str}\"");
            let st = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Vyra",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &quoted,
                    "/f",
                ])
                .status()
                .map_err(|e| format!("reg çalıştırılamadı: {e}"))?;
            if !st.success() {
                return Err("Windows başlangıç kaydı yazılamadı".into());
            }
        } else {
            let _ = std::process::Command::new("reg")
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Vyra",
                    "/f",
                ])
                .status();
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (enable, bin_str);
        Err("bu işletim sisteminde otomatik başlatma desteklenmiyor".into())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::systemd_unit;

    #[test]
    fn birim_duyulan_metni_gunluge_yazdirmaz() {
        let u = systemd_unit("/x/vyra-app");
        assert!(u.contains("ExecStart=/x/vyra-app\n"));
        assert!(
            !u.contains("VYRA_LOG"),
            "VYRA_LOG journal'a konuşma metni sızdırır"
        );
    }
}
