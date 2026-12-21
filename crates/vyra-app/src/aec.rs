//! İsteğe bağlı (opt-in) Linux PipeWire WebRTC yankı iptali (AEC).
//!
//! Yalnız kullanıcı Ayarlar → Ses altından açıkça açtığında devreye girer (`echo_cancel = true`).
//! Vyra'ya özel bir sanal giriş (`vyra_aec_in`) açar, sistem varsayılan mikrofon/hoparlörünü
//! (Discord, tarayıcı, oyunlar) ASLA değiştirmez ve kapatılırken veya uygulama çıkarken modülü
//! temiz biçimde geri kaldırır (`pactl unload-module`).

#[cfg(target_os = "linux")]
use std::process::Command;
#[cfg(target_os = "linux")]
use std::sync::Mutex;
#[cfg(target_os = "linux")]
use vyra_core::LockExt;

/// Vyra'ya özel sanal yankı-iptalli mikrofon kaynağı adı.
pub const SOURCE_NAME: &str = "vyra_aec_in";

#[cfg(target_os = "linux")]
static MODULE_ID: Mutex<Option<u32>> = Mutex::new(None);

/// Bu sistemde PipeWire WebRTC AEC modülü kullanılabilir mi?
pub fn is_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        let has_lib = [
            "/usr/lib/spa-0.2/aec/libspa-aec-webrtc.so",
            "/usr/lib64/spa-0.2/aec/libspa-aec-webrtc.so",
            "/usr/lib/x86_64-linux-gnu/spa-0.2/aec/libspa-aec-webrtc.so",
            "/usr/lib/aarch64-linux-gnu/spa-0.2/aec/libspa-aec-webrtc.so",
        ]
        .iter()
        .any(|p| std::path::Path::new(p).is_file());
        if !has_lib {
            return false;
        }
        Command::new("pactl")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// `pactl load-module` çıktısındaki modül numarasını ayrıştırır.
fn parse_module_id(stdout: &str) -> Option<u32> {
    stdout.trim().parse::<u32>().ok()
}

#[cfg(target_os = "linux")]
fn pactl_stdout(args: &[&str]) -> Option<String> {
    let o = Command::new("pactl").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Vyra'ya özel WebRTC AEC sanal kaynağını yükler (varsayılan ses aygıtını değiştirmeden).
/// Zaten yüklüyse yeni modül açmaz. Başarılı olursa hedef kaynak adını (`vyra_aec_in`) döndürür.
pub fn enable() -> Result<&'static str, String> {
    #[cfg(target_os = "linux")]
    {
        let mut guard = MODULE_ID.lock_safe();
        if guard.is_some() {
            return Ok(SOURCE_NAME);
        }
        if !is_available() {
            return Err("PipeWire WebRTC yankı iptali kütüphanesi bulunamadı".into());
        }
        let prev_source = pactl_stdout(&["get-default-source"]);
        let prev_sink = pactl_stdout(&["get-default-sink"]);

        let out = Command::new("pactl")
            .args([
                "load-module",
                "module-echo-cancel",
                "aec_method=webrtc",
                &format!("source_name={SOURCE_NAME}"),
                "source_properties=node.description=VyraAEC,priority.session=0",
                "sink_name=vyra_aec_out",
                "sink_properties=node.description=VyraAECSink,priority.session=0",
            ])
            .output()
            .map_err(|e| format!("pactl çalıştırılamadı: {e}"))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "module-echo-cancel yüklenemedi".into()
            } else {
                err
            });
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let id = parse_module_id(&stdout)
            .ok_or_else(|| format!("beklenmeyen pactl modül kimliği: {}", stdout.trim()))?;
        *guard = Some(id);

        // PipeWire/WirePlumber varsayılan aygıtı sanal düğüme çektiyse anında eski varsayılana döndür.
        if let Some(ref src) = prev_source {
            if pactl_stdout(&["get-default-source"]).as_deref() != Some(src.as_str()) {
                let _ = Command::new("pactl")
                    .args(["set-default-source", src])
                    .status();
            }
        }
        if let Some(ref snk) = prev_sink {
            if pactl_stdout(&["get-default-sink"]).as_deref() != Some(snk.as_str()) {
                let _ = Command::new("pactl")
                    .args(["set-default-sink", snk])
                    .status();
            }
        }
        Ok(SOURCE_NAME)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("Yankı iptali yalnızca Linux PipeWire üzerinde desteklenir".into())
    }
}

/// Vyra tarafından açılan AEC modülünü temiz biçimde kaldırır.
pub fn disable() {
    #[cfg(target_os = "linux")]
    {
        let id = MODULE_ID.lock_safe().take();
        if let Some(id) = id {
            let _ = Command::new("pactl")
                .args(["unload-module", &id.to_string()])
                .status();
        }
    }
}

/// Şu an aktif bir Vyra AEC sanal kaynağı varsa adını döndürür.
#[cfg(test)]
pub fn active_source() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    {
        MODULE_ID.lock_safe().map(|_| SOURCE_NAME)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modul_kimligi_ayristirilir() {
        assert_eq!(parse_module_id("42\n"), Some(42));
        assert_eq!(parse_module_id(" 536870912 "), Some(536870912));
        assert_eq!(parse_module_id(""), None);
        assert_eq!(parse_module_id("Failure"), None);
    }

    #[test]
    fn baslangicta_aec_aktif_degil() {
        assert_eq!(active_source(), None);
    }
}
