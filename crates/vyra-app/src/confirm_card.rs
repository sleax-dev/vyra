//! Onay kartı: kapatma/yeniden başlatma isteğini kullanıcıya gösterir ve yalnız **fiziksel** bir
//! fare dokunuşunun ardından gelen "Onayla" tıklamasını kabul eder (bkz. `vyra_core::confirm`).
//!
//! Model karta tıklayamaz: MCP'nin giriş araçları istek beklerken kapalıdır. Üstüne, kart gösterildikten
//! sonra gerçek bir fare olayı görülmemişse onay reddedilir: Vyra'nın kendi sanal aygıtlarından (`vyra-*`)
//! gelen tıklamalar izleyicide sayılmaz. Fare izleyicisi yoksa (ör. /dev/input erişimi) onay verilemez.
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Emitter;
use vyra_core::LockExt;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Fiziksel cihazda en son görülen sol tıklama basışı (ms). Linux'ta `watch_user_press` (hareket sayılmaz,
/// sanal aygıtlar dışlanır); macOS/Windows'ta henüz basış ayrımı yok, `watch_user_mouse` dokunuşu sayılır (daha zayıf).
static LAST_PRESS: AtomicU64 = AtomicU64::new(0);
/// Basış ile onay tıklaması arasında geçebilecek en uzun süre (ms): gerçek tıklamada basış ile `click` olayı
/// arası onlarca ms'dir; daha eski bir basış, kullanıcının başka yere tıkladığını gösterir.
const PRESS_WINDOW_MS: u64 = 700;
/// Kartın gösterildiği an ve kimliği.
static SHOWN: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// Fiziksel sol tıklama basışı görüldü.
pub fn note_physical_press() {
    LAST_PRESS.store(now_ms(), Ordering::SeqCst);
}

/// `watch_user_mouse` dokunuşu: yalnız basış izleyicisi olmayan platformlarda basış yerine geçer.
pub fn note_physical_touch() {
    #[cfg(not(target_os = "linux"))]
    note_physical_press();
}

/// Onay yalnız kart gösterildikten **sonra**, **hemen önce** gerçekleşen fiziksel bir tıklama basışıyla geçerlidir.
/// Fare hareketi tek başına yetmez; böylece kullanıcı kartı okumak için fareyi oynatırken gelen yazılım tıklaması
/// ya da klavyeyle etkinleştirme (basış yok) reddedilir.
fn approval_ok(shown: u64, last_press: u64, now: u64) -> bool {
    last_press >= shown && now.saturating_sub(last_press) <= PRESS_WINDOW_MS
}

/// Arka planda bekleyen istekleri izler; yeni istek gelince kartı açar, bitince temizler.
pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut last = String::new();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            match vyra_core::confirm::pending() {
                Some(p) if p.id != last => {
                    last = p.id.clone();
                    *SHOWN.lock_safe() = Some((p.id.clone(), now_ms()));
                    crate::show_pill(&app);
                    let _ = app.emit(
                        "confirm-ask",
                        json!({
                            "id": p.id,
                            "action": p.action,
                            "detail": p.detail,
                            "secs": vyra_core::confirm::TTL_SECS
                        }),
                    );
                }
                None if !last.is_empty() => {
                    last.clear();
                    *SHOWN.lock_safe() = None;
                    let _ = app.emit("confirm-clear", ());
                }
                _ => {}
            }
        }
    });
}

#[tauri::command]
pub fn confirm_answer(id: String, approve: bool, app: tauri::AppHandle) -> Result<(), String> {
    if approve {
        let shown = SHOWN
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(i, _)| *i == id)
            .map(|(_, t)| *t)
            .ok_or("bu onay kartı artık geçerli değil")?;
        if !approval_ok(shown, LAST_PRESS.load(Ordering::SeqCst), now_ms()) {
            // Kart ve istek yerinde kalır: gerçek bir tıklama hâlâ onaylayabilir.
            return Err("Onay, gerçek bir fare tıklamasıyla gelmedi; işlem yapılmadı.".into());
        }
    }
    let p = vyra_core::confirm::resolve(&id)?;
    let label = if vyra_core::confirm::is_power_action(&p.action) {
        if approve {
            vyra_core::sysops::power_execute(&p.action)?
        } else {
            "Reddedildi".to_string()
        }
    } else {
        vyra_core::confirm::write_decision(&p.id, approve)?;
        if approve {
            "Onaylandı".to_string()
        } else {
            "Reddedildi".to_string()
        }
    };
    let _ = app.emit("confirm-clear", ());
    let _ = app.emit("pill-state", json!({"state": "idle", "label": label}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{approval_ok, PRESS_WINDOW_MS};

    #[test]
    fn onay_yalniz_karttan_sonra_ve_hemen_onceki_fiziksel_basisla_gecerli() {
        let shown = 1_000;
        assert!(approval_ok(shown, 5_000, 5_100), "taze basış geçerli");
        assert!(approval_ok(shown, 5_000, 5_000 + PRESS_WINDOW_MS));
        assert!(
            !approval_ok(shown, 5_000, 5_000 + PRESS_WINDOW_MS + 1),
            "eski basış geçersiz"
        );
        assert!(
            !approval_ok(shown, 999, 1_050),
            "karttan önceki basış sayılmaz"
        );
        assert!(
            !approval_ok(shown, 0, 1_050),
            "hiç basış yoksa ret (ör. klavye ya da hareket)"
        );
    }
}
