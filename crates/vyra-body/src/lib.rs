//! İşletim sistemine göre `Body` uygulamaları (Linux Wayland/KDE, macOS CoreGraphics/JXA, Windows Win32/UIA).
#[cfg(target_os = "linux")]
pub mod a11y;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod shot;
#[cfg(target_os = "windows")]
pub mod windows;

use std::sync::Arc;
use vyra_core::body::{Body, NoBody};

/// İki nokta arasında yumuşak kübik ease-out (`1 - (1 - t)^3`) ara konumlarını üretir (sürükleme ve kısa adımlar).
pub fn glide_points(from: (i32, i32), to: (i32, i32), steps: usize) -> Vec<(i32, i32)> {
    let n = steps.max(1);
    let mut pts = Vec::with_capacity(n);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let ease = 1.0 - (1.0 - t).powi(3);
        let x = from.0 as f64 + (to.0 - from.0) as f64 * ease;
        let y = from.1 as f64 + (to.1 - from.1) as f64 * ease;
        pts.push((x.round() as i32, y.round() as i32));
    }
    pts
}

/// Mesafe ve işlem hızına (`fast`, `balanced`, `deliberate`) uyarlı profesyonel imleç yörüngesi üretir:
/// - Fitts Yasası: kısa mesafe şimşek gibi, uzun mesafe akıcı ama hiç yavaşlamadan hedefine oturur.
/// - Hafif organik kuadratik Bézier yay (≤10–22 px): düz robot çizgisi yerine doğal, keskin yönelim.
/// - `fast`: keskin ease-out ("tak-tak", ~65–135 ms, 166 Hz); `balanced`/`deliberate`: yumuşak ease-in-out.
///
/// Dönen değer: `(ara_noktalar, adım_aralığı_ms)`.
pub fn plan_glide(from: (i32, i32), to: (i32, i32), speed_mode: &str) -> (Vec<(i32, i32)>, u64) {
    let dx = (to.0 - from.0) as f64;
    let dy = (to.1 - from.1) as f64;
    let dist = dx.hypot(dy);
    if dist < 4.0 {
        return (vec![to], 0);
    }

    let (min_steps, max_steps, step_ms, max_arc, use_ease_out) = match speed_mode {
        "deliberate" => (18usize, 44usize, 8u64, 22.0f64, false),
        "balanced" => (14usize, 32usize, 7u64, 15.0f64, false),
        _ => (11usize, 22usize, 6u64, 9.0f64, true),
    };

    // Mesafeye göre adım sayısı: 80 px → min_steps, 1100+ px → max_steps (yumuşak karekök ölçeği).
    let norm = ((dist - 60.0).max(0.0) / 1040.0).clamp(0.0, 1.0).sqrt();
    let n = (min_steps as f64 + (max_steps - min_steps) as f64 * norm).round() as usize;
    let n = n.clamp(min_steps, max_steps);

    // Çok hafif organik kavis: yatay/dikey yöne göre tutarlı taraf, kısa mesafede sıfıra yakın.
    let arc_mag = if dist < 90.0 {
        0.0
    } else {
        (dist * 0.028).min(max_arc)
    };
    let sign = if (dx >= 0.0) == (dy >= 0.0) {
        -1.0
    } else {
        1.0
    };
    let nx = -dy / dist;
    let ny = dx / dist;
    let cx = (from.0 as f64 + to.0 as f64) * 0.5 + nx * arc_mag * sign;
    let cy = (from.1 as f64 + to.1 as f64) * 0.5 + ny * arc_mag * sign;

    let mut pts = Vec::with_capacity(n);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let u = if use_ease_out {
            // Hızlı mod: anında çıkış, keskin iniş (güçlü ease-out).
            1.0 - (1.0 - t).powf(3.0)
        } else if t < 0.5 {
            // Dengeli / Kontrollü: doğal hızlanma ve yavaşlama (kübik ease-in-out).
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
        };
        let inv = 1.0 - u;
        let x = inv * inv * from.0 as f64 + 2.0 * inv * u * cx + u * u * to.0 as f64;
        let y = inv * inv * from.1 as f64 + 2.0 * inv * u * cy + u * u * to.1 as f64;
        pts.push((x.round() as i32, y.round() as i32));
    }
    if let Some(last) = pts.last_mut() {
        *last = to;
    }
    (pts, step_ms)
}

/// Fiziksel fare hareketini veya tıklamasını (Vyra'nın kendi sanal faresini dışlayarak) tüm platformlarda pasif izler.
/// Fiziksel **sol tıklama basışını** izler (hareket sayılmaz); izlenen aygıt sayısını döndürür.
/// Yalnız Linux'ta uygulanır (sanal aygıtları `BUS_VIRTUAL` ile dışlar); diğer platformlarda `0` döner ve
/// çağıran `watch_user_mouse` ile yetinir.
pub fn watch_user_press(on_press: impl Fn() + Send + Sync + 'static) -> usize {
    #[cfg(target_os = "linux")]
    return linux::watch_user_press(on_press);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = on_press;
        0
    }
}

/// Kullanıcı elini fareye koyduğunda `on_touch` çağrılır.
pub fn watch_user_mouse(on_touch: impl Fn() + Send + Sync + 'static) {
    #[cfg(target_os = "linux")]
    linux::watch_user_mouse(on_touch);
    #[cfg(target_os = "macos")]
    macos::watch_user_mouse(on_touch);
    #[cfg(target_os = "windows")]
    windows::watch_user_mouse(on_touch);
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let _ = on_touch;
}

/// Bu işletim sistemi için beden. Kurulamazsa nedeniyle birlikte `NoBody` döner.
pub fn default_body() -> (Arc<dyn Body>, Option<String>) {
    #[cfg(target_os = "linux")]
    match linux::LinuxBody::new() {
        Ok(b) => return (Arc::new(b), None),
        Err(e) => return (Arc::new(NoBody), Some(e)),
    }
    #[cfg(target_os = "macos")]
    match macos::MacBody::new() {
        Ok(b) => return (Arc::new(b), None),
        Err(e) => return (Arc::new(NoBody), Some(e)),
    }
    #[cfg(target_os = "windows")]
    match windows::WindowsBody::new() {
        Ok(b) => return (Arc::new(b), None),
        Err(e) => return (Arc::new(NoBody), Some(e)),
    }
    #[allow(unreachable_code)]
    (
        Arc::new(NoBody),
        Some("Bu işletim sistemi için beden henüz yok".into()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kubik_suzulen_noktalar_hedefte_biter() {
        let pts = glide_points((100, 200), (500, 600), 12);
        assert_eq!(pts.len(), 12);
        assert_eq!(pts.last(), Some(&(500, 600)));
        // Kübik ease-out: ilk yarı mesafenin yarısından fazlasını alır (hızlı başlar, yumuşak iner).
        assert!(pts[5].0 > 350 && pts[5].1 > 450);
    }

    #[test]
    fn uc_hiz_modu_dogru_siralanir_ve_hedefte_biter() {
        let (f_pts, f_ms) = plan_glide((200, 300), (1100, 750), "fast");
        let (b_pts, b_ms) = plan_glide((200, 300), (1100, 750), "balanced");
        let (d_pts, d_ms) = plan_glide((200, 300), (1100, 750), "deliberate");

        assert_eq!(f_pts.last(), Some(&(1100, 750)));
        assert_eq!(b_pts.last(), Some(&(1100, 750)));
        assert_eq!(d_pts.last(), Some(&(1100, 750)));

        let f_dur = f_pts.len() as u64 * f_ms;
        let b_dur = b_pts.len() as u64 * b_ms;
        let d_dur = d_pts.len() as u64 * d_ms;
        assert!(
            f_dur < b_dur && b_dur < d_dur,
            "süre sırası: fast={f_dur}ms < balanced={b_dur}ms < deliberate={d_dur}ms"
        );
        assert!(f_dur <= 160, "fast modu şimşek gibi olmalı: {f_dur}ms");
        assert!(d_dur <= 420, "deliberate bile akıcı kalmalı: {d_dur}ms");
    }
}
