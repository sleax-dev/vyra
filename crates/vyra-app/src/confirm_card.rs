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

/// Fiziksel farede en son görülen dokunuş (ms). `watch_user_mouse` çağrısı günceller.
static LAST_TOUCH: AtomicU64 = AtomicU64::new(0);
/// Kartın gösterildiği an ve kimliği.
static SHOWN: Mutex<Option<(String, u64)>> = Mutex::new(None);

pub fn note_physical_touch() {
    LAST_TOUCH.store(now_ms(), Ordering::SeqCst);
}

/// Onay yalnız kart gösterildikten sonra bir fiziksel dokunuş görüldüyse geçerlidir.
fn physical_after(shown: u64, last_touch: u64) -> bool {
    last_touch >= shown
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
                        json!({"id": p.id, "action": p.action, "secs": vyra_core::confirm::TTL_SECS}),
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
        if !physical_after(shown, LAST_TOUCH.load(Ordering::SeqCst)) {
            // Kart ve istek yerinde kalır: gerçek bir tıklama hâlâ onaylayabilir.
            return Err("Onay, fiziksel bir fare hareketi olmadan geldi; işlem yapılmadı.".into());
        }
    }
    let p = vyra_core::confirm::resolve(&id)?;
    let label = if approve {
        vyra_core::sysops::power_execute(&p.action)?
    } else {
        "Reddedildi".to_string()
    };
    let _ = app.emit("confirm-clear", ());
    let _ = app.emit("pill-state", json!({"state": "idle", "label": label}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::physical_after;

    #[test]
    fn onay_yalniz_kartten_sonra_gelen_fiziksel_dokunusla_gecerli() {
        assert!(physical_after(1000, 1000));
        assert!(physical_after(1000, 5000));
        assert!(
            !physical_after(1000, 999),
            "kartten önceki dokunuş sayılmaz"
        );
        assert!(!physical_after(1000, 0), "hiç dokunuş yoksa ret");
    }
}
