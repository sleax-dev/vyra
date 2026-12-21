//! Kullanıcının söylediği metni bekleyen ajana ileten kuyruk.
pub mod autostart;
pub mod body;
pub mod clients;
pub mod clock;
pub mod confirm;
pub mod control;
pub mod cursor_fx;
pub mod desktop;
pub mod doctor;
pub mod focus;
pub mod guard;
pub mod history;
pub mod ipc;
pub mod langs;
pub mod launch;
pub mod machine;
pub mod media;
pub mod memory;
pub mod perf;
pub mod settings;
pub mod sysops;

use std::{collections::VecDeque, sync::Mutex, time::Duration};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Inbox {
    q: Mutex<VecDeque<String>>,
    n: Notify,
}

impl Inbox {
    pub fn push(&self, text: String) {
        self.q.lock_safe().push_back(text);
        self.n.notify_one(); // izin saklanır: push, bekleyenden önce gelse de kaybolmaz
    }

    /// Kuyrukta metin varsa hemen, yoksa en çok `max` kadar bekleyip döner.
    /// Birikmiş metinler tek seferde, satır satır birleşik gelir.
    pub async fn listen(&self, max: Duration) -> Option<String> {
        if let Some(t) = self.drain() {
            return Some(t);
        }
        let _ = tokio::time::timeout(max, self.n.notified()).await;
        self.drain()
    }

    fn drain(&self) -> Option<String> {
        let mut q = self.q.lock_safe();
        if q.is_empty() {
            return None;
        }
        Some(q.drain(..).collect::<Vec<_>>().join("\n"))
    }
}

/// `Mutex::lock()` zehirlenince (başka bir iş parçacığı kilidi tutarken çöktü) çökmek yerine devam eder:
/// ses/imleç gibi uzun yaşayan iş parçacıklarındaki düz durum (sayaç, kuyruk) bu durumda da tutarlıdır.
pub trait LockExt<T> {
    fn lock_safe(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> LockExt<T> for std::sync::Mutex<T> {
    fn lock_safe(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bos_kuyruk_zaman_asimiyla_none_doner() {
        assert_eq!(
            Inbox::default().listen(Duration::from_millis(30)).await,
            None
        );
    }

    #[tokio::test]
    async fn bekleyen_sonra_gelen_metni_alir() {
        let i = std::sync::Arc::new(Inbox::default());
        let j = i.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            j.push("youtube'a aç".into());
        });
        assert_eq!(
            i.listen(Duration::from_secs(2)).await.as_deref(),
            Some("youtube'a aç")
        );
    }

    #[tokio::test]
    async fn once_gelen_metin_kaybolmaz_ve_birikenler_birlesir() {
        let i = Inbox::default();
        i.push("bir".into());
        i.push("iki".into());
        assert_eq!(
            i.listen(Duration::from_millis(10)).await.as_deref(),
            Some("bir\niki")
        );
        assert_eq!(i.listen(Duration::from_millis(10)).await, None);
    }
}
