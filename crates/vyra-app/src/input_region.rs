//! Pill penceresi sabit genişlikte ve en fazla kart boyunda; görünen kısmı bundan küçük (boşta 132 px).
//! Pencerenin saydam kısmı altındaki uygulamanın tıklamasını yutmasın diye girdi bölgesi panelin gerçek
//! şekline (yuvarlak köşeli kapsül/kart) daraltılır. Bulanıklıktan bağımsızdır: cam kapalı olsa da çalışır.
use gtk::prelude::*;
use std::sync::Mutex;
use vyra_core::LockExt;

/// Son bildirilen şekil (x, y, w, h, r): pencere yeniden boyutlanınca/gösterilince GTK bölgeyi sıfırlar, buradan geri yüklenir.
type Shape = (i32, i32, i32, i32, i32);
static LAST: Mutex<Option<Shape>> = Mutex::new(None);

/// Son şekli yeniden uygular (ana iş parçacığında çağrılmalı).
pub fn reapply(win: &tauri::WebviewWindow) {
    let last = *LAST.lock_safe();
    if let Some((x, y, w, h, r)) = last {
        apply(win, x, y, w, h, r);
    }
}

/// Girdi bölgesini panelin şekline ayarlar (pencere içi mantıksal piksel). Sıfır alan verilirse bölge kaldırılır.
pub fn set(win: &tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32, r: i32) {
    *LAST.lock_safe() = Some((x, y, w, h, r));
    apply(win, x, y, w, h, r);
}

fn apply(win: &tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32, r: i32) {
    let Ok(gtk_win) = win.gtk_window() else {
        return;
    };
    let Some(gdk_win) = gtk_win.window() else {
        return;
    };
    if w <= 0 || h <= 0 {
        gdk_win.input_shape_combine_region(&gtk::cairo::Region::create(), 0, 0);
        return;
    }
    let rects: Vec<gtk::cairo::RectangleInt> = crate::blur::rounded(x, y, w, h, r, false)
        .into_iter()
        .map(|(rx, ry, rw, rh)| gtk::cairo::RectangleInt::new(rx, ry, rw, rh))
        .collect();
    let region = gtk::cairo::Region::create_rectangles(&rects);
    gtk_win.input_shape_combine_region(Some(&region));
    gdk_win.input_shape_combine_region(&region, 0, 0);
}

/// Pencere içi mantıksal nokta, son bildirilen panel şeklinin içinde mi (köşe yuvarlaklığı yok sayılır).
pub fn contains(px: f64, py: f64) -> bool {
    LAST.lock_safe().is_some_and(|(x, y, w, h, _)| {
        px >= f64::from(x) && px < f64::from(x + w) && py >= f64::from(y) && py < f64::from(y + h)
    })
}
