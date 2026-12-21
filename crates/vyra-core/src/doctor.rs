//! `vyra-mcp doctor [--json]`: kurulumun gerçekten çalışıp çalışmayacağını söyleyen salt okunur denetim.
//! Hiçbir şeyi değiştirmez, ağa çıkmaz; yalnız dosya/ortam/süreç durumuna bakar.
use crate::{clients, confirm, guard::DesktopClaim};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Debug, PartialEq)]
pub struct Check {
    pub id: &'static str,
    pub ok: bool,
    pub detail: String,
    /// Başarısızsa kullanıcıya düzeltme ipucu.
    pub hint: Option<String>,
}

fn check(id: &'static str, ok: bool, detail: impl Into<String>, hint: &str) -> Check {
    Check {
        id,
        ok,
        detail: detail.into(),
        hint: (!ok && !hint.is_empty()).then(|| hint.to_string()),
    }
}

/// `dir`: Vyra veri klasörü (test için dışarıdan verilir).
pub fn run(dir: &Path) -> Vec<Check> {
    let mut v = vec![check(
        "version",
        true,
        format!("vyra {}", env!("CARGO_PKG_VERSION")),
        "",
    )];

    let writable = std::fs::create_dir_all(dir).is_ok()
        && std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(".doctor"))
            .is_ok();
    let _ = std::fs::remove_file(dir.join(".doctor"));
    v.push(check(
        "data_dir",
        writable,
        dir.display().to_string(),
        "Veri klasörüne yazılamıyor: izinleri ve VYRA_DATA_DIR değerini kontrol et.",
    ));

    // Tek yazıcı kilidi: alınabiliyorsa masaüstünü şu an kimse sürmüyor.
    let lock = match DesktopClaim::try_acquire(dir) {
        Ok(_) => ("boşta".to_string(), true),
        Err(crate::guard::ClaimError::Busy(_)) => (
            "başka bir Vyra istemcisi masaüstünü kullanıyor".into(),
            true,
        ),
        Err(e) => (format!("{e:?}"), false),
    };
    v.push(check(
        "runtime_lock",
        lock.1,
        lock.0,
        "runtime.lock açılamıyor: veri klasörü izinlerine bak.",
    ));

    let pend = confirm::pending_in(dir, now());
    v.push(check(
        "pending_confirmation",
        pend.is_none(),
        pend.map_or("yok".into(), |p| {
            format!("kullanıcı onayı bekleyen istek: {}", p.action)
        }),
        "Ekrandaki onay kartını onayla ya da reddet; istek 60 sn içinde kendiliğinden düşer.",
    ));

    #[cfg(target_os = "linux")]
    {
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        let wl = std::env::var_os("WAYLAND_DISPLAY").is_some();
        v.push(check(
            "session",
            session == "wayland" || session == "x11" || wl,
            format!("{session} (WAYLAND_DISPLAY={wl})"),
            "Grafik oturumu bulunamadı: Vyra bir masaüstü oturumunun içinden çalışmalı.",
        ));
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let desktop_low = desktop.to_lowercase();
        let supported_wm = desktop_low.contains("kde")
            || std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
            || std::env::var_os("SWAYSOCK").is_some()
            || (session == "x11" && clients::which("wmctrl").is_some());
        v.push(check(
            "desktop",
            supported_wm,
            if desktop.is_empty() {
                session.clone()
            } else {
                desktop
            },
            "Tam pencere/odak yönetimi KDE Wayland, Hyprland, Sway ve X11 (wmctrl) üzerinde desteklenir.",
        ));
        let aec_lib = Path::new("/usr/lib/spa-0.2/aec/libspa-aec-webrtc.so").is_file()
            || Path::new("/usr/lib64/spa-0.2/aec/libspa-aec-webrtc.so").is_file();
        v.push(check(
            "echo_cancel",
            true,
            if aec_lib {
                "PipeWire WebRTC AEC hazır"
            } else {
                "kurulu değil (opsiyonel)"
            },
            "",
        ));
        let uinput = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .is_ok();
        v.push(check(
            "uinput",
            uinput,
            if uinput { "yazılabilir" } else { "erişim yok" },
            "Kullanıcıyı `input` grubuna ekle (sudo usermod -aG input $USER) ve oturumu yeniden aç.",
        ));
        let evdev = std::fs::read_dir("/dev/input")
            .map(|d| {
                d.filter_map(Result::ok)
                    .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
                    .any(|e| std::fs::File::open(e.path()).is_ok())
            })
            .unwrap_or(false);
        v.push(check(
            "physical_input_watch",
            evdev,
            if evdev { "/dev/input okunabilir" } else { "okunamıyor" },
            "Fiziksel fare izleyicisi (kontrolü geri verme, çift Esc, onay kartı) için `input` grubu gerekir; onay kartı olmadan kapatma yapılamaz.",
        ));
    }

    let found: Vec<&str> = clients::detect()
        .into_iter()
        .filter_map(|(c, p)| p.map(|_| c.id))
        .collect();
    v.push(check(
        "ai_clients",
        !found.is_empty(),
        if found.is_empty() {
            "hiçbiri".into()
        } else {
            found.join(", ")
        },
        "Bir yapay zekâ istemcisi kur (ör. Claude Code); Vyra sihirbazında \"Tek tıkla kur\" var.",
    ));
    let rpc_detail = match crate::control::status() {
        Ok(r) => format!(
            "çevrimiçi (pid={}, ai={})",
            r.pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into()),
            r.client.as_deref().unwrap_or("yok")
        ),
        Err(_) => "çevrimdışı (doğrudan MCP araçları yine çalışır)".into(),
    };
    v.push(check("control_rpc", true, rpc_detail, ""));
    v
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// İnsan okunur çıktı.
pub fn render(checks: &[Check]) -> String {
    checks
        .iter()
        .map(|c| {
            let mark = if c.ok { "TAMAM " } else { "SORUN " };
            let hint = c
                .hint
                .as_deref()
                .map(|h| format!("\n         → {h}"))
                .unwrap_or_default();
            format!("{mark} {:<22} {}{hint}", c.id, c.detail)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vyra-doctor-{}", crate::ipc::new_token()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn temiz_klasorde_temel_denetimler_gecer() {
        let d = tmp();
        let c = run(&d);
        let get = |id: &str| c.iter().find(|x| x.id == id).unwrap();
        assert!(get("version").ok && get("data_dir").ok && get("runtime_lock").ok);
        assert!(get("pending_confirmation").ok);
        assert!(!d.join(".doctor").exists(), "denetim iz bırakmamalı");
    }

    #[test]
    fn bekleyen_onay_sorun_olarak_gorunur_ve_ipucu_verir() {
        let d = tmp();
        confirm::request_in(&d, "reboot", now()).unwrap();
        let c = run(&d);
        let p = c.iter().find(|x| x.id == "pending_confirmation").unwrap();
        assert!(!p.ok && p.hint.is_some() && p.detail.contains("reboot"));
        assert!(render(&c).contains("SORUN"));
    }

    #[test]
    fn json_cikti_sozlesmesi() {
        let c = run(&tmp());
        let j = serde_json::to_value(&c).unwrap();
        assert!(j[0]["id"] == "version" && j[0]["ok"] == true && j[0]["hint"].is_null());
    }
}
