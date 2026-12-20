//! Fiziksel onay kapısı: kapatma/yeniden başlatma gibi geri alınamaz işlemleri **modelin değil
//! kullanıcının** onaylaması için bekleyen-istek deposu.
//!
//! Akış: MCP `system(shutdown|reboot)` yalnız bir istek yazar ([`request`]); uygulama (ayrı süreç) isteği
//! kartta gösterir ve kullanıcının ekrandaki tıklamasıyla [`resolve`] eder. Model bu çağrıyı yapamaz:
//! MCP'de onay veren bir araç yoktur. İstek beklerken MCP'nin giriş araçları kapanır ([`pending`]), böylece
//! model karttaki düğmeye kendisi tıklayamaz.
use crate::ipc::data_dir;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Bekleyen isteğin ömrü; dolunca istek düşer ve giriş araçları açılır.
pub const TTL_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub id: String,
    /// `poweroff` ya da `reboot`.
    pub action: String,
    pub expires: u64,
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

/// Yalnız bilinen eylemler istenebilir; kullanıcı metni dosyaya asla girmez.
fn valid(action: &str) -> bool {
    matches!(action, "poweroff" | "reboot")
}

fn parse(s: &str) -> Option<Pending> {
    let mut l = s.lines();
    let (id, action, exp) = (l.next()?, l.next()?, l.next()?);
    if !valid(action) {
        return None;
    }
    Some(Pending {
        id: id.to_string(),
        action: action.to_string(),
        expires: exp.parse().ok()?,
    })
}

/// Yeni bir bekleyen istek yazar (varsa eskisini ezer). Dosya yalnız sahibi tarafından okunur.
pub fn request_in(dir: &Path, action: &str, at: u64) -> Result<Pending, String> {
    if !valid(action) {
        return Err(format!("geçersiz onay eylemi: {action}"));
    }
    let p = Pending {
        id: crate::ipc::new_token(),
        action: action.to_string(),
        expires: at + TTL_SECS,
    };
    let f = file(dir);
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&f)
        .and_then(|mut h| {
            h.write_all(format!("{}\n{}\n{}\n", p.id, p.action, p.expires).as_bytes())
        })
        .map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn request(action: &str) -> Result<Pending, String> {
    request_in(&data_dir(), action, now())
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
}
