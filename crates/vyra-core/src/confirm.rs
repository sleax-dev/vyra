//! Fiziksel onay kapısı: kapatma/yeniden başlatma, kalıcı silme (`Shift+Delete`) ve terminalde
//! yıkıcı/yönetici komutları gibi geri alınamaz işlemleri **modelin değil kullanıcının** onaylaması
//! için bekleyen-istek deposu.
//!
//! Akış: MCP (veya `sysops::power`) bir istek yazar ([`request`] / [`request_with_detail`]); uygulama
//! (ayrı süreç) isteği kartta gösterir ve kullanıcının ekrandaki **fiziksel fare tıklamasıyla**
//! [`resolve`] eder. Model bu çağrıyı yapamaz: MCP'de onay veren bir araç yoktur ve istek beklerken
//! tüm MCP giriş araçları kapanır ([`pending`]).
//! Günlük eylemler (mesaj gönderme, Enter, uygulama açma, normal tıklama) bu kapıya ASLA takılmaz.
use crate::ipc::data_dir;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Bekleyen isteğin ömrü; dolunca istek düşer ve giriş araçları açılır.
pub const TTL_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub id: String,
    /// `poweroff`, `reboot`, `permanent_delete`, `admin_command`, `destructive_command`.
    pub action: String,
    pub expires: u64,
    /// Kullanıcıya kartta gösterilecek kısa, tek satırlık güvenli özet (boş olabilir).
    pub detail: String,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file(dir: &Path) -> PathBuf {
    dir.join("confirm").join("pending.txt")
}

fn decision_file(dir: &Path, id: &str) -> PathBuf {
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    dir.join("confirm").join(format!("decision_{safe}.txt"))
}

/// Yalnız bilinen eylemler istenebilir; keyfi eylem adı dosyaya asla girmez.
fn valid(action: &str) -> bool {
    matches!(
        action,
        "poweroff" | "reboot" | "permanent_delete" | "admin_command" | "destructive_command"
    )
}

/// Güç eylemleri doğrudan `vyra-app` tarafından yürütülür; diğerleri bekleyen MCP çağrısına karar döner.
pub fn is_power_action(action: &str) -> bool {
    matches!(action, "poweroff" | "reboot")
}

fn sanitize_detail(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(96)
        .collect()
}

fn parse(s: &str) -> Option<Pending> {
    let mut l = s.lines();
    let (id, action, exp) = (l.next()?, l.next()?, l.next()?);
    if !valid(action) {
        return None;
    }
    let detail = l.next().map(sanitize_detail).unwrap_or_default();
    Some(Pending {
        id: id.to_string(),
        action: action.to_string(),
        expires: exp.parse().ok()?,
        detail,
    })
}

/// Yeni bir bekleyen istek yazar (varsa eskisini ezer). Dosya yalnız sahibi tarafından okunur.
pub fn request_with_detail_in(
    dir: &Path,
    action: &str,
    detail: &str,
    at: u64,
) -> Result<Pending, String> {
    if !valid(action) {
        return Err(format!("geçersiz onay eylemi: {action}"));
    }
    let clean_detail = sanitize_detail(detail);
    let p = Pending {
        id: crate::ipc::new_token(),
        action: action.to_string(),
        expires: at + TTL_SECS,
        detail: clean_detail.clone(),
    };
    let f = file(dir);
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let body = if clean_detail.is_empty() {
        format!("{}\n{}\n{}\n", p.id, p.action, p.expires)
    } else {
        format!("{}\n{}\n{}\n{}\n", p.id, p.action, p.expires, clean_detail)
    };
    o.open(&f)
        .and_then(|mut h| h.write_all(body.as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn request_in(dir: &Path, action: &str, at: u64) -> Result<Pending, String> {
    request_with_detail_in(dir, action, "", at)
}

pub fn request(action: &str) -> Result<Pending, String> {
    request_in(&data_dir(), action, now())
}

pub fn request_with_detail(action: &str, detail: &str) -> Result<Pending, String> {
    request_with_detail_in(&data_dir(), action, detail, now())
}

/// Süresi dolmamış bekleyen isteği döndürür; dolmuşsa dosyayı siler.
pub fn pending_in(dir: &Path, at: u64) -> Option<Pending> {
    let f = file(dir);
    let p = fs::read_to_string(&f).ok().as_deref().and_then(parse);
    match p {
        Some(p) if p.expires > at => Some(p),
        _ => {
            let _ = fs::remove_file(&f);
            None
        }
    }
}

pub fn pending() -> Option<Pending> {
    pending_in(&data_dir(), now())
}

/// Kullanıcı kararı: kimlik eşleşirse isteği siler ve döndürür (onay/ret ayrımı çağıranda).
pub fn resolve_in(dir: &Path, id: &str, at: u64) -> Result<Pending, String> {
    let p = pending_in(dir, at).ok_or("bekleyen onay yok ya da süresi doldu")?;
    if p.id != id {
        return Err("onay kimliği eşleşmiyor".into());
    }
    let _ = fs::remove_file(file(dir));
    Ok(p)
}

pub fn resolve(id: &str) -> Result<Pending, String> {
    resolve_in(&data_dir(), id, now())
}

/// `vyra-app` fiziksel tıklama kararını bekleyen MCP çağrısına iletir (`0600`).
pub fn write_decision_in(dir: &Path, id: &str, approved: bool) -> Result<(), String> {
    let f = decision_file(dir, id);
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let txt = if approved { "approved\n" } else { "rejected\n" };
    o.open(&f)
        .and_then(|mut h| h.write_all(txt.as_bytes()))
        .map_err(|e| e.to_string())
}

pub fn write_decision(id: &str, approved: bool) -> Result<(), String> {
    write_decision_in(&data_dir(), id, approved)
}

/// Karar yazıldıysa tek seferlik okur ve dosyayı siler.
pub fn take_decision_in(dir: &Path, id: &str) -> Option<bool> {
    let f = decision_file(dir, id);
    let s = fs::read_to_string(&f).ok()?;
    let _ = fs::remove_file(&f);
    match s.trim() {
        "approved" => Some(true),
        "rejected" => Some(false),
        _ => None,
    }
}

/// MCP çağrısının bekleyen fiziksel onayı beklemesi (`runtime.lock` tutulmadan çağrılır).
pub fn wait_decision(id: &str, started_ms: u64, max_wait: Duration) -> Result<bool, String> {
    let dir = data_dir();
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline {
        if let Some(approved) = take_decision_in(&dir, id) {
            return Ok(approved);
        }
        if crate::cursor_fx::yielded_since(started_ms) {
            let _ = resolve(id);
            return Ok(false);
        }
        if pending_in(&dir, now()).is_none_or(|p| p.id != id) {
            // İstek kapandıysa son bir kez karar dosyasına bak.
            return Ok(take_decision_in(&dir, id).unwrap_or(false));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let _ = resolve(id);
    Ok(false)
}

/// Odaktaki pencere bir terminal/kabuk uygulaması mı?
/// Terminal dışı uygulamalarda (Discord, notlar, kod editörü) "sudo" veya "rm -rf" yazmak onay kartı açmaz.
pub fn is_terminal_window(class: &str, caption: &str) -> bool {
    let c = class.to_lowercase();
    let cap = caption.to_lowercase();
    const TERMS: &[&str] = &[
        "konsole",
        "kitty",
        "alacritty",
        "wezterm",
        "foot",
        "xterm",
        "gnome-terminal",
        "xfce4-terminal",
        "tilix",
        "terminator",
        "urxvt",
        "ghostty",
        "herdr",
        "warp",
        "powershell",
        "pwsh",
        "cmd.exe",
        "windowsterminal",
        "iterm",
        "terminal",
    ];
    TERMS.iter().any(|t| c.contains(t) || cap.contains(t))
}

/// Tuş birleşimi fiziksel onay gerektiriyor mu?
/// Yalnız kalıcı silme (`Shift+Delete`); günlük tuşlar (Enter, Delete, Backspace...) asla kapıya takılmaz.
pub fn classify_key(combo: &str) -> Option<(&'static str, String)> {
    let (mods, key) = crate::body::parse_combo(combo)?;
    let shift = mods.iter().any(|m| m == "shift");
    if shift && matches!(key.as_str(), "delete" | "del") {
        return Some(("permanent_delete", "Shift+Delete (kalıcı silme)".into()));
    }
    None
}

/// Terminal penceresine yazılan metin geri alınamaz yıkıcı veya yönetici (`sudo`) komutu mu?
/// Günlük sohbet/yazı pencerelerinde her zaman `None` döner.
pub fn classify_typed_text(
    text: &str,
    focus_class: &str,
    focus_caption: &str,
) -> Option<(&'static str, String)> {
    if !is_terminal_window(focus_class, focus_caption) {
        return None;
    }
    let norm = text
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm.is_empty() {
        return None;
    }
    // Kabuk ayırıcılarıyla ayrılmış alt komutları tek tek incele (örn. "cd /tmp && rm -rf *").
    let segments: Vec<&str> = norm
        .split([';', '|', '&', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    const DESTRUCTIVE_PREFIXES: &[&str] = &[
        "rm -rf",
        "rm -fr",
        "rm -r ",
        "rm --recursive",
        "shred ",
        "wipefs ",
        "mkfs.",
        "mkfs ",
        "dd if=",
        "del /f",
        "del /s",
        "rmdir /s",
        "format ",
    ];
    for seg in &segments {
        let bare = seg
            .strip_prefix("sudo ")
            .or_else(|| seg.strip_prefix("pkexec "))
            .or_else(|| seg.strip_prefix("doas "))
            .unwrap_or(seg)
            .trim();
        if DESTRUCTIVE_PREFIXES.iter().any(|p| bare.starts_with(p))
            || (bare.contains("remove-item")
                && bare.contains("-recurse")
                && bare.contains("-force"))
        {
            return Some(("destructive_command", sanitize_detail(text)));
        }
    }
    for seg in &segments {
        if seg.starts_with("sudo ")
            || *seg == "sudo"
            || seg.starts_with("pkexec ")
            || seg.starts_with("doas ")
            || seg.starts_with("su -")
            || seg.starts_with("runas ")
        {
            return Some(("admin_command", sanitize_detail(text)));
        }
    }
    None
}

/// Onay beklenirken MCP giriş araçlarının döndürdüğü hata.
pub const INPUT_BLOCKED: &str = "Kullanıcının onay kartı ekranda bekliyor: tıklama, tuş ve yazma geçici olarak kapalı. Kullanıcıya kartı onaylamasını ya da reddetmesini söyle ve bekle; onayı sen veremezsin.";

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("vyra-confirm-{}", crate::ipc::new_token()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn istek_yazilir_okunur_ve_cozulur() {
        let d = tmp();
        let p = request_in(&d, "poweroff", 100).unwrap();
        assert_eq!(pending_in(&d, 110), Some(p.clone()));
        assert!(resolve_in(&d, &p.id, 120).is_ok());
        assert_eq!(pending_in(&d, 120), None, "çözülen istek kalmamalı");
    }

    #[test]
    fn yanlis_kimlikle_cozulemez_ve_istek_korunur() {
        let d = tmp();
        let p = request_in(&d, "reboot", 100).unwrap();
        assert!(resolve_in(&d, "tahmin", 101).is_err());
        assert_eq!(pending_in(&d, 102), Some(p));
    }

    #[test]
    fn suresi_dolan_istek_dusurulur() {
        let d = tmp();
        let p = request_in(&d, "poweroff", 100).unwrap();
        assert!(resolve_in(&d, &p.id, 100 + TTL_SECS).is_err());
        assert_eq!(pending_in(&d, 100 + TTL_SECS + 1), None);
        assert!(!file(&d).exists(), "süresi dolan dosya silinmeli");
    }

    #[test]
    fn bilinmeyen_eylem_reddedilir() {
        let d = tmp();
        assert!(request_in(&d, "rm -rf /", 1).is_err());
        assert!(request_in(&d, "sleep", 1).is_err());
        assert_eq!(pending_in(&d, 1), None);
    }

    #[test]
    fn bozuk_dosya_istek_sayilmaz() {
        let d = tmp();
        fs::create_dir_all(file(&d).parent().unwrap()).unwrap();
        fs::write(file(&d), "x\nformat-c\n999999999999\n").unwrap();
        assert_eq!(pending_in(&d, 1), None);
    }

    #[test]
    fn yeni_istek_eskisini_ezer() {
        let d = tmp();
        let a = request_in(&d, "poweroff", 100).unwrap();
        let b = request_in(&d, "reboot", 101).unwrap();
        assert!(resolve_in(&d, &a.id, 102).is_err(), "eski kimlik geçersiz");
        assert_eq!(resolve_in(&d, &b.id, 102).unwrap().action, "reboot");
    }

    #[test]
    fn karar_dosyasi_yazilir_ve_tek_seferde_okunur() {
        let d = tmp();
        let p = request_with_detail_in(&d, "permanent_delete", "Shift+Delete", 100).unwrap();
        assert_eq!(pending_in(&d, 105).unwrap().detail, "Shift+Delete");
        write_decision_in(&d, &p.id, true).unwrap();
        assert_eq!(take_decision_in(&d, &p.id), Some(true));
        assert_eq!(take_decision_in(&d, &p.id), None, "karar tek seferlik");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn yikici_siniflandirici_gunluk_isleri_engellemez() {
        // Tuşlar: yalnız Shift+Delete takılır; Enter, Delete, Ctrl+C serbest.
        assert_eq!(classify_key("shift+delete").unwrap().0, "permanent_delete");
        assert_eq!(classify_key("Shift+Del").unwrap().0, "permanent_delete");
        assert!(classify_key("Delete").is_none());
        assert!(classify_key("Enter").is_none());
        assert!(classify_key("ctrl+c").is_none());

        // Terminal dışı pencerelerde (Discord/tarayıcı) "sudo" veya "rm -rf" yazmak takılmaz!
        assert!(classify_typed_text("sudo pacman -Syu", "discord", "Genel").is_none());
        assert!(classify_typed_text("rm -rf /tmp/x", "zen", "GitHub").is_none());

        // Terminalde yıkıcı ve yönetici komutları yakalanır; normal komutlar serbest.
        assert_eq!(
            classify_typed_text("rm -rf ./build", "konsole", "bash")
                .unwrap()
                .0,
            "destructive_command"
        );
        assert_eq!(
            classify_typed_text("cd /tmp && sudo rm -rf x", "herdr-app", "Herdr")
                .unwrap()
                .0,
            "destructive_command"
        );
        assert_eq!(
            classify_typed_text("sudo systemctl restart nginx", "kitty", "shell")
                .unwrap()
                .0,
            "admin_command"
        );
        assert!(classify_typed_text("git status", "konsole", "bash").is_none());
        assert!(classify_typed_text("ls -la", "herdr-app", "Herdr").is_none());
    }
}
