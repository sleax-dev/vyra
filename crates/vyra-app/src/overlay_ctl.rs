//! Canlı imleç efekti üst katman denetleyicisi (`vyra-body` telemetrisi → Linux GTK / cross-OS WebView katmanı).
#[cfg(target_os = "linux")]
use crate::overlay_linux;
#[cfg(not(target_os = "linux"))]
use serde_json::json;
use std::sync::Mutex;
#[cfg(not(target_os = "linux"))]
use tauri::{Emitter, Manager, PhysicalPosition};
use vyra_core::settings::Settings;
use vyra_core::LockExt;

#[cfg(not(target_os = "linux"))]
static OVERLAY_MON: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
#[cfg(not(target_os = "linux"))]
static OVERLAY_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_FX_ACTIVITY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static FX_MONS: Mutex<Option<(std::time::Instant, Vec<vyra_core::body::Monitor>)>> =
    Mutex::new(None);

/// Vyra imleci şu son 2,5 saniyede aktif olarak yönetiyor mu?
pub fn cursor_actively_controlled() -> bool {
    LAST_FX_ACTIVITY
        .lock_safe()
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(2500))
}

fn cached_monitors(app: &tauri::AppHandle) -> Vec<vyra_core::body::Monitor> {
    let mut g = FX_MONS.lock_safe();
    if let Some((t, ref ms)) = *g {
        if t.elapsed() < std::time::Duration::from_secs(5) && !ms.is_empty() {
            return ms.clone();
        }
    }
    let ms = crate::query_monitors(app);
    if !ms.is_empty() {
        *g = Some((std::time::Instant::now(), ms.clone()));
    }
    ms
}

/// Canlı imleç efekti üst katman penceresini boşta gizler (%0 CPU/GPU).
#[tauri::command]
pub fn overlay_hide(app: tauri::AppHandle) {
    *LAST_FX_ACTIVITY.lock_safe() = None;
    #[cfg(target_os = "linux")]
    {
        let _ = app.run_on_main_thread(overlay_linux::hide_now);
    }
    #[cfg(not(target_os = "linux"))]
    {
        *OVERLAY_MON.lock_safe() = None;
        if let Some(w) = app.get_webview_window("overlay") {
            let _ = w.hide();
        }
    }
}

/// Ayarlar > Ekran: canlı imleç efekti + dokununca duraklat özelliğini anında açar/kapatır.
#[tauri::command]
pub fn set_cursor_fx(enabled: bool, app: tauri::AppHandle) -> Result<(), String> {
    let mut s = Settings::load();
    s.cursor_fx = enabled;
    s.save()?;
    if !enabled {
        overlay_hide(app);
    }
    Ok(())
}

/// `vyra-body`'den gelen imleç telemetrisini uygun monitördeki %100 tıklama-geçiren şeffaf katmana aktarır.
pub fn handle_cursor_fx(app: &tauri::AppHandle, ev: vyra_core::cursor_fx::FxEvent) {
    use vyra_core::cursor_fx::FxEvent;
    match ev {
        FxEvent::Done | FxEvent::Yielded => {
            *LAST_FX_ACTIVITY.lock_safe() = None;
            let yielded = matches!(ev, FxEvent::Yielded);
            #[cfg(target_os = "linux")]
            {
                let _ = app.run_on_main_thread(move || overlay_linux::finish(yielded));
            }
            #[cfg(not(target_os = "linux"))]
            {
                let tag = if yielded { "yielded" } else { "done" };
                let _ = app.emit_to("overlay", "cursor-fx", json!({"t": tag}));
                let gen = OVERLAY_GEN.load(std::sync::atomic::Ordering::Relaxed);
                let a = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(if yielded {
                        240
                    } else {
                        440
                    }));
                    if OVERLAY_GEN.load(std::sync::atomic::Ordering::Relaxed) == gen {
                        let a2 = a.clone();
                        let _ = a.run_on_main_thread(move || overlay_hide(a2));
                    }
                });
            }
        }
        FxEvent::Start { x, y }
        | FxEvent::Move { x, y }
        | FxEvent::Drag { x, y }
        | FxEvent::Click { x, y, .. } => {
            if !Settings::load().cursor_fx {
                return;
            }
            *LAST_FX_ACTIVITY.lock_safe() = Some(std::time::Instant::now());
            let ms = cached_monitors(app);
            let mon = ms
                .iter()
                .find(|m| x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height)
                .or_else(|| ms.iter().find(|m| m.primary))
                .or_else(|| ms.first())
                .map(|m| (m.x, m.y, m.width, m.height))
                .unwrap_or((0, 0, 1920, 1080));
            #[cfg(target_os = "linux")]
            {
                let (kind, btn) = match ev {
                    FxEvent::Start { .. } => (3u8, None),
                    FxEvent::Move { .. } => (0u8, None),
                    FxEvent::Drag { .. } => (1u8, None),
                    FxEvent::Click { btn, .. } => (2u8, Some(btn)),
                    _ => return,
                };
                let _ =
                    app.run_on_main_thread(move || overlay_linux::push_event(mon, x, y, kind, btn));
            }

            #[cfg(not(target_os = "linux"))]
            {
                let lx = x - mon.0;
                let ly = y - mon.1;
                let gen = OVERLAY_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                let need_place = {
                    let mut cur = OVERLAY_MON.lock_safe();
                    if *cur != Some(mon) {
                        *cur = Some(mon);
                        true
                    } else {
                        false
                    }
                };
                if need_place {
                    let a = app.clone();
                    let (mx, my, mw, mh) = mon;
                    let _ = app.run_on_main_thread(move || {
                        let w = match a.get_webview_window("overlay") {
                            Some(w) => Some(w),
                            None => tauri::WebviewWindowBuilder::new(
                                &a,
                                "overlay",
                                tauri::WebviewUrl::App("overlay.html".into()),
                            )
                            .title("Vyra Overlay")
                            .inner_size(mw.max(1) as f64, mh.max(1) as f64)
                            .decorations(false)
                            .transparent(true)
                            .always_on_top(true)
                            .skip_taskbar(true)
                            .focused(false)
                            .shadow(false)
                            .visible(false)
                            .build()
                            .ok(),
                        };
                        if let Some(w) = w {
                            let _ = w.set_size(tauri::PhysicalSize::new(
                                mw.max(1) as u32,
                                mh.max(1) as u32,
                            ));
                            let _ = w.set_position(PhysicalPosition::new(mx, my));
                            let _ = w.set_ignore_cursor_events(true);
                            let _ = w.show();
                            let _ = w.set_always_on_top(true);
                            let _ = w.set_ignore_cursor_events(true);
                        }
                    });
                }
                let payload = match ev {
                    FxEvent::Start { .. } => json!({"t": "start", "x": lx, "y": ly}),
                    FxEvent::Move { .. } => json!({"t": "move", "x": lx, "y": ly}),
                    FxEvent::Drag { .. } => json!({"t": "drag", "x": lx, "y": ly}),
                    FxEvent::Click { btn, .. } => {
                        json!({"t": "click", "x": lx, "y": ly, "btn": btn})
                    }
                    _ => return,
                };
                let _ = app.emit_to("overlay", "cursor-fx", payload);
                let a_wd = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1700));
                    if OVERLAY_GEN.load(std::sync::atomic::Ordering::Relaxed) == gen {
                        let a2 = a_wd.clone();
                        let _ = a_wd.run_on_main_thread(move || overlay_hide(a2));
                    }
                });
            }
        }
    }
}
