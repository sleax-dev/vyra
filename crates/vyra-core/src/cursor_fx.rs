//! Canlı imleç izi/efekti ve kullanıcı-dokunuşu duraklatma (yield) yerel telemetri kanalı.
//!
//! - `vyra-app` açılışta `127.0.0.1:0` üzerinde hafif bir UDP dinleyici açar ve portunu `<veri>/fx_port` dosyasına yazar.
//! - `vyra-body` (`vyra-mcp` veya `vyra-app` içinde, Linux/macOS/Windows) her imleç hareketinde/tıklamada
//!   engelleyici olmayan (non-blocking) küçük JSON paketleri yollar (<0,05 ms).
//! - Kullanıcı fiziksel faresine dokunduğunda `vyra-app` `trigger_yield()` ile `<veri>/yield_stamp` dosyasını günceller;
//!   `vyra-body` süzülmenin her karesinde `is_yielded_since()` ile bunu kontrol edip tıklamadan önce anında durur (<16 ms).
use crate::ipc::data_dir;
use crate::LockExt;
use serde::{Deserialize, Serialize};
use std::{
    net::UdpSocket,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// macOS `CGEventSourceUserData` ve Windows `dwExtraInfo` için Vyra sanal girdi imzası (`"VYRA"`).
/// Fiziksel fare izleyicisi bu imzayı taşıyan olayları yok sayar; yalnız kullanıcının gerçek dokunuşunu yakalar.
pub const VIRTUAL_TAG: u64 = 0x5659_5241;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FxEvent {
    Start { x: i32, y: i32 },
    Move { x: i32, y: i32 },
    Drag { x: i32, y: i32 },
    Click { x: i32, y: i32, btn: String },
    Done,
    Yielded,
}

fn port_path() -> PathBuf {
    data_dir().join("fx_port")
}

fn yield_path() -> PathBuf {
    data_dir().join("yield_stamp")
}

fn cursor_pos_path() -> PathBuf {
    data_dir().join("cursor_pos")
}

/// Gerçek işletim sistemi imleç konumunu (KWin/body tarafından güncellenir) kaydeder.
pub fn write_cursor_pos(x: i32, y: i32) {
    let p = cursor_pos_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, format!("{x},{y},{}", now_ms()));
}

/// Son kaydedilen gerçek imleç konumunu döndürür (1 saatten tazeyse; KWin her hareketi günceller).
pub fn read_cursor_pos() -> Option<(i32, i32)> {
    let s = std::fs::read_to_string(cursor_pos_path()).ok()?;
    let mut parts = s.trim().split(',');
    let x: i32 = parts.next()?.parse().ok()?;
    let y: i32 = parts.next()?.parse().ok()?;
    let ts: u64 = parts.next()?.parse().ok()?;
    if now_ms().saturating_sub(ts) <= 3_600_000 {
        Some((x, y))
    } else {
        None
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `vyra-app` açılışta çağırır: loopback UDP dinleyicisi başlatır, her pakette `on_event` çağırır.
pub fn start_receiver(on_event: impl Fn(FxEvent) + Send + 'static) {
    let Ok(sock) = UdpSocket::bind("127.0.0.1:0") else {
        return;
    };
    let Ok(addr) = sock.local_addr() else {
        return;
    };
    let p = port_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, addr.port().to_string());
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        while let Ok((n, _)) = sock.recv_from(&mut buf) {
            if let Ok(ev) = serde_json::from_slice::<FxEvent>(&buf[..n]) {
                on_event(ev);
            }
        }
    });
}

/// Kullanıcı fiziksel fareye dokunduğunda `vyra-app` çağırır: çalışan imleç süzülmesi anında durur.
pub fn trigger_yield() {
    let p = yield_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, now_ms().to_string());
    emit(&FxEvent::Yielded);
}

/// Yeni bir eylem/süzülme başlarken şimdiki zaman damgasını döndürür.
pub fn mark_action_start() -> u64 {
    now_ms()
}

/// `action_start_ms` sonrasında (veya hemen öncesindeki 150 ms içinde) kullanıcı fiziksel fareye dokundu mu?
pub fn yielded_since(action_start_ms: u64) -> bool {
    let Ok(s) = std::fs::read_to_string(yield_path()) else {
        return false;
    };
    let Ok(ts) = s.trim().parse::<u64>() else {
        return false;
    };
    ts >= action_start_ms.saturating_sub(150)
}

/// `vyra-body` her imleç adımında çağırır: engelleyici olmayan UDP ile `vyra-app` katmanına yollar.
pub fn emit(ev: &FxEvent) {
    static SOCK: Mutex<Option<(UdpSocket, Instant, Option<u16>)>> = Mutex::new(None);
    let mut g = SOCK.lock_safe();
    let need_port = match g.as_ref() {
        None => true,
        Some((_, t, port)) => port.is_none() || t.elapsed() >= Duration::from_secs(2),
    };
    if need_port {
        let port = std::fs::read_to_string(port_path())
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .filter(|&p| p > 0);
        if let Some((_, t, cached)) = g.as_mut() {
            *t = Instant::now();
            *cached = port;
        } else if let Ok(s) = UdpSocket::bind("127.0.0.1:0") {
            let _ = s.set_nonblocking(true);
            *g = Some((s, Instant::now(), port));
        }
    }
    if let Some((sock, _, Some(port))) = g.as_ref() {
        if let Ok(bytes) = serde_json::to_vec(ev) {
            let _ = sock.send_to(&bytes, ("127.0.0.1", *port));
        }
    }
}

/// Ayarlarda canlı imleç efekti açık mı (400 ms önbellekli, disk yükü yok).
pub fn enabled() -> bool {
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut g = CACHE.lock_safe();
    if let Some((t, v)) = *g {
        if t.elapsed() < Duration::from_millis(400) {
            return v;
        }
    }
    let v = crate::settings::Settings::load().cursor_fx;
    *g = Some((Instant::now(), v));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fx_olayi_json_gidip_gelir() {
        let e = FxEvent::Click {
            x: 1520,
            y: 410,
            btn: "left".into(),
        };
        let raw = serde_json::to_string(&e).unwrap();
        let back: FxEvent = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn udp_alici_ve_verici_iletisir() {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let port = sock.local_addr().unwrap().port();
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        let bytes = serde_json::to_vec(&FxEvent::Move { x: 100, y: 200 }).unwrap();
        tx.send_to(&bytes, ("127.0.0.1", port)).unwrap();
        let mut buf = [0u8; 256];
        let (n, _) = sock.recv_from(&mut buf).unwrap();
        assert_eq!(
            serde_json::from_slice::<FxEvent>(&buf[..n]).unwrap(),
            FxEvent::Move { x: 100, y: 200 }
        );
    }
}
