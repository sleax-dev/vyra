//! Masaüstünü süren araçlar için iki koruma:
//! - [`DesktopClaim`]: birden çok istemci (her biri ayrı `vyra-mcp` süreci) aynı anda fare ve
//!   klavyeyi sürmesin diye süreçler arası tek yazıcı kilidi (`runtime.lock`).
//! - [`RepeatGuard`]: modelin aynı eylemi art arda tekrarlamasını (flailing) kod düzeyinde keser.
use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Kilit edinilemedi.
#[derive(Debug)]
pub enum ClaimError {
    /// Başka bir süreç masaüstünü şu anda sürüyor.
    Busy(PathBuf),
    Io(PathBuf, io::Error),
}

/// `runtime.lock` üzerinde engellemeyen, tavsiye niteliğinde dosya kilidi. Süreç ölürse işletim
/// sistemi kilidi bırakır. Dosya silinmez: rakipler hep aynı dosya düğümünü kilitler.
#[derive(Debug)]
pub struct DesktopClaim {
    _file: File,
}

impl DesktopClaim {
    pub fn try_acquire(dir: &Path) -> Result<Self, ClaimError> {
        let path = dir.join("runtime.lock");
        let io_err = |e| ClaimError::Io(path.clone(), e);
        std::fs::create_dir_all(dir).map_err(io_err)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_err)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(ClaimError::Busy(path)),
            Err(TryLockError::Error(e)) => Err(io_err(e)),
        }
    }
}

/// Aynı eylem `limit` kez art arda (her biri bir öncekinden en çok `window` sonra) gelirse engeller.
/// Farklı bir eylem ya da `window` kadar bekleme sayacı sıfırlar. Medya/ses, kaydırma ve bekleme
/// gibi meşru tekrarlar bu korumayı kullanan araçlara dahil edilmez.
#[derive(Debug)]
pub struct RepeatGuard {
    last: Option<(String, Instant)>,
    streak: u32,
    limit: u32,
    window: Duration,
}

impl RepeatGuard {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            last: None,
            streak: 0,
            limit,
            window,
        }
    }

    /// Eylemi kaydeder. `true` dönerse eylem **yapılmamalı** (tekrar sınırı aşıldı).
    pub fn blocks(&mut self, key: &str, now: Instant) -> bool {
        let same = self
            .last
            .as_ref()
            .is_some_and(|(k, t)| k == key && now.saturating_duration_since(*t) <= self.window);
        self.streak = if same { self.streak + 1 } else { 1 };
        self.last = Some((key.to_string(), now));
        self.streak >= self.limit
    }
}

impl Default for RepeatGuard {
    /// 4. özdeş eylem engellenir; 15 sn beklemek sayacı sıfırlar.
    fn default() -> Self {
        Self::new(4, Duration::from_secs(15))
    }
}

/// Eylem yapıldı ama ekran değişmedi: art arda `limit` kez olursa model takılmıştır (DeskDive `ProgressGuard`).
/// Parmak izi gözlemlerden gelir; saf mantık burada, test edilebilir.
pub struct ProgressGuard {
    limit: u32,
    last: Option<u64>,
    acted: bool,
    stuck: u32,
}

impl Default for ProgressGuard {
    fn default() -> Self {
        Self::new(3)
    }
}

impl ProgressGuard {
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            last: None,
            acted: false,
            stuck: 0,
        }
    }

    /// Ekranı değiştirmesi beklenen bir eylem (tıklama, tuş, yazma) yapıldı.
    pub fn acted(&mut self) {
        self.acted = true;
    }

    /// Yeni gözlem. `true` ise art arda `limit` eylem ekranı değiştirmedi.
    pub fn observe(&mut self, fp: u64) -> bool {
        if self.last == Some(fp) {
            if self.acted {
                self.stuck += 1;
            }
        } else {
            self.stuck = 0;
        }
        self.last = Some(fp);
        self.acted = false;
        self.stuck >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vyra-guard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn ikinci_yazici_kilidi_alamaz_birakinca_alir() {
        let dir = tmp("claim");
        let first = DesktopClaim::try_acquire(&dir).unwrap();
        assert!(matches!(
            DesktopClaim::try_acquire(&dir),
            Err(ClaimError::Busy(_))
        ));
        drop(first);
        assert!(DesktopClaim::try_acquire(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dorduncu_ozdes_eylem_engellenir() {
        let mut g = RepeatGuard::default();
        let t = Instant::now();
        let step = Duration::from_millis(500);
        assert!(!g.blocks("click:7", t));
        assert!(!g.blocks("click:7", t + step));
        assert!(!g.blocks("click:7", t + 2 * step));
        assert!(g.blocks("click:7", t + 3 * step));
        assert!(g.blocks("click:7", t + 4 * step)); // engellenen çağrılar sayaç artırır
    }

    #[test]
    fn farkli_eylem_ya_da_bekleme_sayaci_sifirlar() {
        let mut g = RepeatGuard::default();
        let t = Instant::now();
        for i in 0..3 {
            assert!(!g.blocks("a", t + Duration::from_millis(i * 100)));
        }
        assert!(!g.blocks("b", t + Duration::from_millis(400))); // farklı eylem
        assert!(!g.blocks("a", t + Duration::from_millis(500)));
        // pencere dışında bekleyince yeniden başlar
        let mut g = RepeatGuard::default();
        for i in 0..3 {
            assert!(!g.blocks("a", t + Duration::from_millis(i * 100)));
        }
        assert!(!g.blocks("a", t + Duration::from_secs(60)));
    }

    #[test]
    fn ilerleme_koruma_ardisik_etkisiz_eylemde_uyarir() {
        let mut g = ProgressGuard::new(3);
        assert!(!g.observe(1), "ilk gözlem sayılmaz");
        for _ in 0..2 {
            g.acted();
            assert!(!g.observe(1));
        }
        g.acted();
        assert!(g.observe(1), "3. etkisiz eylem uyarır");
        g.acted();
        assert!(!g.observe(2), "ekran değişince sayaç sıfırlanır");
        assert!(!g.observe(2), "eylem yapılmadan aynı gözlem sayılmaz");
    }
}
