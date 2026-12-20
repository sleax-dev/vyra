//! Wayland: panelin arkasındaki masaüstü gerçekten bulanıklaşır. Önce standart `ext_background_effect_v1`
//! (Plasma 6.5+ ve onu destekleyen diğer bileşikleyiciler), yoksa eski KDE arayüzü `org_kde_kwin_blur`.
//! Webview kendi arkasını göremez; cam görünümü ancak pencere yöneticisinin bulanıklığıyla gerçek olur.
//! Bölge panelin o anki biçimini (kapsül/kart) izler, dikdörtgenlerin birleşimi olarak verilir.
//! Protokol yoksa (GNOME, X11, KWin bulanıklığı kapalı) `false` döner ve panel opak renkte kalır.
use gdk_wayland_sys::{gdk_wayland_display_get_wl_display, gdk_wayland_window_get_wl_surface};
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::sync::Mutex;
use vyra_core::LockExt;
use wayland_client::{
    backend::{Backend, ObjectId},
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
    },
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self, Capability, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};

#[derive(Default)]
struct St {
    can_blur: bool,
}
impl Dispatch<ExtBackgroundEffectManagerV1, ()> for St {
    fn event(
        st: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        e: ext_background_effect_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags } = e {
            st.can_blur = flags
                .into_result()
                .is_ok_and(|f| f.contains(Capability::Blur));
        }
    }
}
wayland_client::delegate_noop!(St: ignore ExtBackgroundEffectSurfaceV1);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(St: ignore WlCompositor);
wayland_client::delegate_noop!(St: ignore WlRegion);
wayland_client::delegate_noop!(St: ignore WlSurface);
wayland_client::delegate_noop!(St: ignore OrgKdeKwinBlurManager);
wayland_client::delegate_noop!(St: ignore OrgKdeKwinBlur);

enum Effect {
    Ext(ExtBackgroundEffectSurfaceV1),
    Kde(OrgKdeKwinBlur),
}

struct Blur {
    /// Efektin bağlı olduğu GTK yüzeyi: aynı yüzeye ikinci efekt protokol hatasıdır ve bağlantıyı (uygulamayı) düşürür.
    surface: usize,
    conn: Connection,
    qh: QueueHandle<St>,
    comp: WlCompositor,
    effect: Effect,
}

impl Effect {
    fn release(&self) {
        match self {
            Effect::Ext(e) => e.destroy(),
            Effect::Kde(b) => b.release(),
        }
    }
}

static CUR: Mutex<Option<Blur>> = Mutex::new(None);

/// Pencere her gösterildiğinde (GTK yüzeyi yeniden yaratılır) ana iş parçacığında çağrılır.
/// `None`: yüzey henüz yok (pencere yeni gösterildi), biraz sonra yeniden denenmeli.
pub fn attach(win: &tauri::WebviewWindow) -> Option<bool> {
    match try_attach(win) {
        Ok(()) => Some(true),
        Err(e) if e == NOT_YET => None,
        Err(e) => {
            eprintln!("[vyra] cam bulanıklığı yok: {e}");
            Some(false)
        }
    }
}

const NOT_YET: &str = "Wayland yüzeyi yok";

fn try_attach(win: &tauri::WebviewWindow) -> Result<(), String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err("Wayland oturumu değil".into());
    }
    let gw = win.gtk_window().map_err(|e| e.to_string())?;
    let gdkw = gw.window().ok_or(NOT_YET)?;
    let (surf, disp) = unsafe {
        let w: *mut gdk::ffi::GdkWindow = gdkw.to_glib_none().0;
        let d: *mut gdk::ffi::GdkDisplay = gdkw.display().to_glib_none().0;
        (
            gdk_wayland_window_get_wl_surface(w as *mut _),
            gdk_wayland_display_get_wl_display(d as *mut _),
        )
    };
    if surf.is_null() || disp.is_null() {
        return Err(NOT_YET.into());
    }
    let mut cur = CUR.lock_safe();
    if cur.as_ref().is_some_and(|b| b.surface == surf as usize) {
        return Ok(()); // zaten bağlı
    }
    if let Some(old) = cur.take() {
        old.effect.release();
        let _ = old.conn.flush();
    }
    // GTK'nın bağlantısını paylaşırız (kendi kuyruğumuzla); yüzey GTK'nındır, biz yalnız ona bulanıklık ekleriz.
    let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(disp as *mut _) });
    let (globals, mut q) = registry_queue_init::<St>(&conn).map_err(|e| e.to_string())?;
    let qh = q.handle();
    let comp: WlCompositor = globals.bind(&qh, 1..=4, ()).map_err(|e| e.to_string())?;
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surf as *mut _) }
        .map_err(|e| e.to_string())?;
    let surface = WlSurface::from_id(&conn, id).map_err(|e| e.to_string())?;
    let mut st = St::default();
    let effect = if let Ok(m) = globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()) {
        q.roundtrip(&mut st).map_err(|e| e.to_string())?; // yetenekler bağlanınca gelir
        if !st.can_blur {
            return Err("bileşikleyici şu an bulanıklık yapmıyor (efekt kapalı)".into());
        }
        Effect::Ext(m.get_background_effect(&surface, &qh, ()))
    } else if let Ok(m) = globals.bind::<OrgKdeKwinBlurManager, _, _>(&qh, 1..=1, ()) {
        Effect::Kde(m.create(&surface, &qh, ()))
    } else {
        return Err("pencere yöneticisi pencere arkası bulanıklık sunmuyor".into());
    };
    q.roundtrip(&mut st).map_err(|e| e.to_string())?;
    *cur = Some(Blur {
        surface: surf as usize,
        conn,
        qh,
        comp,
        effect,
    });
    Ok(())
}

/// Panel gizlenirken çağrılır: GTK yüzeyi yok edilir, sonraki gösterimde yeni yüzeye yeniden bağlanır.
pub fn detach() {
    if let Some(old) = CUR.lock_safe().take() {
        old.effect.release();
        let _ = old.conn.flush();
    }
}

/// Bulanıklık bölgesini panelin biçimine ayarlar (pencere içi mantıksal piksel).
pub fn shape(win: &tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32, r: i32) {
    let cur = CUR.lock_safe();
    let Some(b) = cur.as_ref() else { return };
    let region = b.comp.create_region(&b.qh, ());
    for (rx, ry, rw, rh) in rounded(x, y, w, h, r, false) {
        region.add(rx, ry, rw, rh);
    }
    match &b.effect {
        Effect::Ext(e) => e.set_blur_region(Some(&region)),
        Effect::Kde(k) => {
            k.set_region(Some(&region));
            k.commit();
        }
    }
    region.destroy();
    let _ = b.conn.flush();
    // Bölge bir sonraki yüzey işlemesinde geçerli olur: durağan panelde de hemen çizilsin.
    if let Ok(gw) = win.gtk_window() {
        gw.queue_draw();
    }
}

/// Yuvarlak köşeli dikdörtgen → satır şeritleri (aynı içe girintili satırlar birleşir).
/// `top` yanlışsa üst köşeler düzdür (üst çubuğa yapışık çentik).
pub fn rounded(x: i32, y: i32, w: i32, h: i32, r: i32, top: bool) -> Vec<(i32, i32, i32, i32)> {
    let r = r.clamp(0, w.min(h) / 2) as f64;
    let mut out: Vec<(i32, i32, i32, i32)> = vec![];
    for i in 0..h {
        let fi = i as f64 + 0.5;
        let d = if top && fi < r {
            r - fi
        } else if fi > h as f64 - r {
            fi - (h as f64 - r)
        } else {
            0.0
        };
        let inset = if d > 0.0 {
            (r - (r * r - d * d).max(0.0).sqrt()).round() as i32
        } else {
            0
        };
        let (rx, rw) = (x + inset, w - 2 * inset);
        if rw <= 0 {
            continue;
        }
        match out.last_mut() {
            Some(l) if l.0 == rx && l.2 == rw && l.1 + l.3 == y + i => l.3 += 1,
            _ => out.push((rx, y + i, rw, 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::rounded;

    #[test]
    fn kosesiz_tek_dikdortgen() {
        assert_eq!(rounded(10, 5, 100, 40, 0, true), vec![(10, 5, 100, 40)]);
    }

    #[test]
    fn centik_ust_kenari_duz() {
        let v = rounded(0, 0, 132, 34, 17, false);
        assert_eq!(
            v.first().unwrap(),
            &(0, 0, 132, v.first().unwrap().3),
            "üst satır tam genişlik"
        );
        assert!(v.last().unwrap().2 < 132, "alt köşeler yuvarlak");
    }

    #[test]
    fn kapsul_simetrik_ve_icinde() {
        let v = rounded(0, 0, 200, 48, 24, true);
        assert!(v.iter().all(|&(x, _, w, _)| x >= 0 && x + w <= 200));
        assert_eq!(v.first().unwrap().1, 0);
        let last = v.last().unwrap();
        assert_eq!(last.1 + last.3, 48);
        // üst ve alt uçlar dar, orta tam genişlik
        assert!(v.first().unwrap().2 < 200 && v.iter().any(|r| r.2 == 200));
        let area: i32 = v.iter().map(|r| r.2 * r.3).sum();
        let ideal = 200.0 * 48.0 - (4.0 - std::f64::consts::PI) * 24.0 * 24.0;
        assert!(
            (area as f64 - ideal).abs() / ideal < 0.02,
            "alan {area} ≈ {ideal}"
        );
    }
}
