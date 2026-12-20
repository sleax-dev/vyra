//! Linux (Wayland & X11): %100 tıklama-geçiren (click-through) saf GTK3 + Cairo canlı imleç efekti katmanı.
//!
//! - Tek `wl_surface` (WebKitGTK alt yüzeyi yok): hem GTK/GDK `pass_through` + 0×0 boş `cairo::Region`,
//!   hem doğrudan Wayland `wl_surface.set_input_region(empty)` ile tüm tıklamalar altındaki pencereye geçer.
//! - Boncuksuz tek parça sivrilen kuyruk poligonu (tapered ribbon), keskin tek halka tıklama vuruşu
//!   ve imleci gecikmesiz izleyen `"Vyra"` stüdyo rozeti.
use gdk_wayland_sys::{gdk_wayland_display_get_wl_display, gdk_wayland_window_get_wl_surface};
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use serde::Deserialize;
use std::{
    cell::RefCell,
    f64::consts::PI,
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant},
};
use wayland_client::{
    backend::{Backend, ObjectId},
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
    },
    Connection, Dispatch, Proxy, QueueHandle,
};

type Rgb = (f64, f64, f64);
type Rect = (i32, i32, i32, i32);

#[derive(Deserialize, Clone, Copy, Debug)]
struct ScreenArea {
    gx: i32,
    gy: i32,
    gw: i32,
    gh: i32,
    ax: i32,
    ay: i32,
    aw: i32,
    ah: i32,
}

static SCREEN_AREAS: Mutex<Vec<ScreenArea>> = Mutex::new(Vec::new());
static ACTUAL_ORIGIN: Mutex<Option<(Rect, (i32, i32))>> = Mutex::new(None);
static PENDING_MON: Mutex<Option<Rect>> = Mutex::new(None);

/// KWin'in her ekran için bildirdiği `PlacementArea` geometrilerini kaydeder (1. karede 0 px ofset).
pub fn set_screen_areas(json: &str) {
    if let Ok(v) = serde_json::from_str::<Vec<ScreenArea>>(json) {
        if !v.is_empty() {
            *SCREEN_AREAS.lock().unwrap() = v;
        }
    }
}

/// KWin'in `Vyra Overlay` penceresini yerleştirdiği gerçek (x, y) başlangıcını kaydeder.
pub fn set_actual_origin(x: i32, y: i32) {
    if let Some(mon) = *PENDING_MON.lock().unwrap() {
        *ACTUAL_ORIGIN.lock().unwrap() = Some((mon, (x, y)));
    }
}

/// Hedef monitörün yerleştirme alanını (üst/alt çubuk hariç) döndürür; yoksa tam monitörü verir.
fn placement_for(mon: Rect) -> Rect {
    let (mx, my, mw, mh) = mon;
    if let Some(a) = SCREEN_AREAS
        .lock()
        .unwrap()
        .iter()
        .find(|a| a.gx == mx && a.gy == my && a.gw == mw && a.gh == mh)
    {
        return (a.ax, a.ay, a.aw.max(1), a.ah.max(1));
    }
    mon
}

#[derive(Clone, Copy)]
struct ModeTiming {
    trail_ttl: f64,
    ripple_ttl: f64,
    badge_lerp: f64,
    idle_fade: f64,
    hide_after: f64,
}

fn mode_timing() -> ModeTiming {
    static CACHE: Mutex<Option<(Instant, ModeTiming)>> = Mutex::new(None);
    let mut g = CACHE.lock().unwrap();
    if let Some((t, m)) = *g {
        if t.elapsed() < Duration::from_millis(300) {
            return m;
        }
    }
    let m = match vyra_core::settings::Settings::load().speed_mode() {
        "deliberate" => ModeTiming {
            trail_ttl: 0.44,
            ripple_ttl: 0.40,
            badge_lerp: 0.58,
            idle_fade: 0.92,
            hide_after: 1.25,
        },
        "balanced" => ModeTiming {
            trail_ttl: 0.34,
            ripple_ttl: 0.34,
            badge_lerp: 0.68,
            idle_fade: 0.78,
            hide_after: 1.08,
        },
        _ => ModeTiming {
            trail_ttl: 0.25,
            ripple_ttl: 0.28,
            badge_lerp: 0.80,
            idle_fade: 0.62,
            hide_after: 0.90,
        },
    };
    *g = Some((Instant::now(), m));
    m
}

#[derive(Clone)]
struct TrailPt {
    x: f64,
    y: f64,
    t: Instant,
    drag: bool,
}

#[derive(Clone)]
struct Ripple {
    x: f64,
    y: f64,
    t: Instant,
    right: bool,
}

struct FxState {
    win: gtk::Window,
    area: gtk::DrawingArea,
    mon: Option<Rect>,
    placed: Rect,
    visible: bool,
    active: bool,
    last_active: Instant,
    last_click: Option<Instant>,
    cur: Option<(f64, f64)>,
    badge_pos: Option<(f64, f64)>,
    badge_alpha: f64,
    trail: Vec<TrailPt>,
    ripples: Vec<Ripple>,
    tick_running: bool,
    accent: String,
    light: bool,
    hide_at: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<RefCell<FxState>>>> = const { RefCell::new(None) };
}

struct WlSt;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WlSt {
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
wayland_client::delegate_noop!(WlSt: ignore WlCompositor);
wayland_client::delegate_noop!(WlSt: ignore WlRegion);
wayland_client::delegate_noop!(WlSt: ignore WlSurface);

struct WlInputHelper {
    disp: usize,
    conn: Connection,
    qh: QueueHandle<WlSt>,
    comp: WlCompositor,
}

static WL_HELPER: Mutex<Option<WlInputHelper>> = Mutex::new(None);

/// Wayland yüzeyine 0×0 boş girdi bölgesi (`wl_surface.set_input_region(empty)`) yazar.
fn apply_wayland_empty_input(gdkw: &gdk::Window) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    let (surf, disp) = unsafe {
        let w: *mut gdk::ffi::GdkWindow = gdkw.to_glib_none().0;
        let d: *mut gdk::ffi::GdkDisplay = gdkw.display().to_glib_none().0;
        (
            gdk_wayland_window_get_wl_surface(w as *mut _),
            gdk_wayland_display_get_wl_display(d as *mut _),
        )
    };
    if surf.is_null() || disp.is_null() {
        return;
    }
    let mut guard = WL_HELPER.lock().unwrap();
    let need_init = guard.as_ref().is_none_or(|h| h.disp != disp as usize);
    if need_init {
        let conn =
            Connection::from_backend(unsafe { Backend::from_foreign_display(disp as *mut _) });
        if let Ok((globals, q)) = registry_queue_init::<WlSt>(&conn) {
            let qh = q.handle();
            if let Ok(comp) = globals.bind::<WlCompositor, _, _>(&qh, 1..=4, ()) {
                *guard = Some(WlInputHelper {
                    disp: disp as usize,
                    conn,
                    qh,
                    comp,
                });
            }
        }
    }
    if let Some(h) = guard.as_ref() {
        if let Ok(id) = unsafe { ObjectId::from_ptr(WlSurface::interface(), surf as *mut _) } {
            if let Ok(surface) = WlSurface::from_id(&h.conn, id) {
                let empty_region = h.comp.create_region(&h.qh, ());
                surface.set_input_region(Some(&empty_region));
                empty_region.destroy();
                surface.commit();
                let _ = h.conn.flush();
            }
        }
    }
}

/// Hem GTK widget ağacı hem GDK pencere ağacı hem de Wayland yüzeyinde tam tıklama-geçirgenlik uygular.
fn apply_empty_input(win: &gtk::Window) {
    let empty = gtk::cairo::Region::create();
    fn walk_widget(w: &gtk::Widget, empty: &gtk::cairo::Region) {
        w.input_shape_combine_region(Some(empty));
        if let Some(gdkw) = w.window() {
            gdkw.set_pass_through(true);
            gdkw.input_shape_combine_region(empty, 0, 0);
            for child in gdkw.children() {
                child.set_pass_through(true);
                child.input_shape_combine_region(empty, 0, 0);
            }
            apply_wayland_empty_input(&gdkw);
        }
        if let Ok(container) = w.clone().downcast::<gtk::Container>() {
            container.foreach(|child| walk_widget(child, empty));
        }
    }
    walk_widget(win.upcast_ref::<gtk::Widget>(), &empty);
}

fn palette_trail(accent: &str, light: bool) -> ([Rgb; 3], Rgb) {
    let to_f = |r: u8, g: u8, b: u8| (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    if light {
        return match accent {
            "cobalt" | "indigo" => (
                [to_f(37, 99, 235), to_f(29, 78, 216), to_f(30, 64, 175)],
                to_f(37, 99, 235),
            ),
            "violet" => (
                [to_f(124, 58, 237), to_f(109, 40, 217), to_f(91, 33, 182)],
                to_f(124, 58, 237),
            ),
            "teal" | "cyan" | "emerald" => (
                [to_f(15, 118, 110), to_f(13, 148, 136), to_f(17, 94, 89)],
                to_f(15, 118, 110),
            ),
            "rose" => (
                [to_f(225, 29, 72), to_f(190, 18, 60), to_f(159, 18, 57)],
                to_f(225, 29, 72),
            ),
            "amber" => (
                [to_f(217, 119, 6), to_f(180, 83, 9), to_f(146, 64, 14)],
                to_f(180, 83, 9),
            ),
            _ => (
                [to_f(113, 113, 122), to_f(63, 63, 70), to_f(17, 17, 22)],
                to_f(17, 17, 22),
            ),
        };
    }
    match accent {
        "cobalt" | "indigo" => (
            [to_f(59, 130, 246), to_f(96, 165, 250), to_f(191, 219, 254)],
            to_f(59, 130, 246),
        ),
        "violet" => (
            [to_f(124, 58, 237), to_f(167, 139, 250), to_f(221, 214, 254)],
            to_f(139, 92, 246),
        ),
        "teal" | "cyan" | "emerald" => (
            [to_f(20, 184, 166), to_f(45, 212, 191), to_f(153, 246, 228)],
            to_f(45, 212, 191),
        ),
        "rose" => (
            [to_f(225, 29, 72), to_f(251, 113, 133), to_f(254, 205, 211)],
            to_f(244, 63, 94),
        ),
        "amber" => (
            [to_f(217, 119, 6), to_f(251, 191, 36), to_f(254, 240, 138)],
            to_f(245, 158, 11),
        ),
        _ => (
            [
                to_f(161, 161, 170),
                to_f(228, 228, 231),
                to_f(255, 255, 255),
            ],
            to_f(244, 244, 246),
        ),
    }
}

fn rounded_rect(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// Boncuk/ek yeri olmadan tek parça sivrilen kuyruk poligonu çizer (Linear/Figma kalitesi).
fn draw_tapered_ribbon(
    cr: &gtk::cairo::Context,
    pts: &[TrailPt],
    now: Instant,
    ttl: f64,
    tr: [Rgb; 3],
) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let head = &pts[n - 1];
    let tail = &pts[0];
    let head_age = (1.0 - now.duration_since(head.t).as_secs_f64() / ttl).clamp(0.0, 1.0);
    if head_age <= 0.02 {
        return;
    }

    let mut left: Vec<(f64, f64)> = Vec::with_capacity(n);
    let mut right: Vec<(f64, f64)> = Vec::with_capacity(n);
    let max_half = if head.drag { 4.2 } else { 2.7 };

    for i in 0..n {
        let p = &pts[i];
        let (dx, dy) = if i == 0 {
            (pts[1].x - p.x, pts[1].y - p.y)
        } else if i == n - 1 {
            (p.x - pts[i - 1].x, p.y - pts[i - 1].y)
        } else {
            (pts[i + 1].x - pts[i - 1].x, pts[i + 1].y - pts[i - 1].y)
        };
        let len = dx.hypot(dy);
        let (nx, ny) = if len > 0.001 {
            (-dy / len, dx / len)
        } else {
            (0.0, 0.0)
        };
        let frac = i as f64 / (n - 1) as f64;
        let age = (1.0 - now.duration_since(p.t).as_secs_f64() / ttl).clamp(0.0, 1.0);
        // Kuyrukta sıfıra inen, uçta yuvarlak kapanan zarif sivrilme.
        let hw = max_half * frac.powf(1.35) * age;
        left.push((p.x + nx * hw, p.y + ny * hw));
        right.push((p.x - nx * hw, p.y - ny * hw));
    }

    // 1. Tek parça pürüzsüz şerit dolgusu (sıfır üst üste binen yuvarlak uç = sıfır boncuk!)
    let grad = gtk::cairo::LinearGradient::new(tail.x, tail.y, head.x, head.y);
    grad.add_color_stop_rgba(0.0, tr[0].0, tr[0].1, tr[0].2, 0.0);
    grad.add_color_stop_rgba(0.45, tr[1].0, tr[1].1, tr[1].2, 0.42 * head_age);
    grad.add_color_stop_rgba(1.0, tr[2].0, tr[2].1, tr[2].2, 0.88 * head_age);

    cr.new_path();
    cr.move_to(left[0].0, left[0].1);
    for &(x, y) in &left[1..] {
        cr.line_to(x, y);
    }
    for &(x, y) in right.iter().rev() {
        cr.line_to(x, y);
    }
    cr.close_path();
    let _ = cr.set_source(&grad);
    let _ = cr.fill();

    // 2. Uçta temiz, küçük yuvarlak nokta (kesik bitişi yumuşatır)
    cr.set_source_rgba(tr[2].0, tr[2].1, tr[2].2, 0.90 * head_age);
    cr.arc(head.x, head.y, max_half * head_age, 0.0, PI * 2.0);
    let _ = cr.fill();
}

fn draw_frame(st: &mut FxState, cr: &gtk::cairo::Context, w: f64, h: f64) {
    let now = Instant::now();
    let timing = mode_timing();

    cr.set_operator(gtk::cairo::Operator::Clear);
    let _ = cr.paint();
    cr.set_operator(gtk::cairo::Operator::Over);

    let (tr, dot_col) = palette_trail(&st.accent, st.light);

    // 1. Boncuksuz tek parça sivrilen şerit izi
    st.trail
        .retain(|p| now.duration_since(p.t).as_secs_f64() < timing.trail_ttl);
    draw_tapered_ribbon(cr, &st.trail, now, timing.trail_ttl, tr);

    // 2. Keskin tek halka tıklama vuruşu ("tak!" geri bildirimi)
    st.ripples.retain(|rp| {
        now.checked_duration_since(rp.t)
            .map(|d| d.as_secs_f64() < timing.ripple_ttl)
            .unwrap_or(true)
    });
    for rp in &st.ripples {
        let Some(dt) = now.checked_duration_since(rp.t) else {
            continue;
        };
        let p = (dt.as_secs_f64() / timing.ripple_ttl).min(1.0);
        let ease = 1.0 - (1.0 - p).powi(3);
        let alpha = (1.0 - p) * (1.0 - p);
        let col = if rp.right { tr[0] } else { tr[2] };
        let radius = 3.5 + ease * 20.5;

        // İlk anda hafif iç parlama, hızla sönümlenir
        if p < 0.35 {
            let fa = (1.0 - p / 0.35) * 0.16;
            cr.set_source_rgba(col.0, col.1, col.2, fa);
            cr.arc(rp.x, rp.y, radius * 0.72, 0.0, PI * 2.0);
            let _ = cr.fill();
        }

        // Keskin dış halka
        cr.set_source_rgba(col.0, col.1, col.2, alpha * 0.92);
        cr.set_line_width((1.85 * (1.0 - p * 0.55)).max(0.8));
        cr.arc(rp.x, rp.y, radius, 0.0, PI * 2.0);
        let _ = cr.stroke();
    }

    // 3. İmlecin sağ altında sıkı takip eden "Vyra" stüdyo rozeti
    let target_alpha = if st.active { 1.0 } else { 0.0 };
    let alpha_step = if st.active { 0.42 } else { 0.24 };
    st.badge_alpha += (target_alpha - st.badge_alpha) * alpha_step;
    if st.badge_alpha > 0.02 {
        if let (Some((cx, cy)), Some((bx, by))) = (st.cur, st.badge_pos.as_mut()) {
            *bx += (cx - *bx) * timing.badge_lerp;
            *by += (cy - *by) * timing.badge_lerp;
            let bw = 58.0;
            let bh = 22.0;
            let mut px = *bx + 14.0;
            let mut py = *by + 16.0;
            if px + bw > w - 8.0 {
                px = *bx - bw - 10.0;
            }
            if py + bh > h - 8.0 {
                py = *by - bh - 10.0;
            }
            px = px.clamp(6.0, (w - bw - 6.0).max(6.0)).round();
            py = py.clamp(6.0, (h - bh - 6.0).max(6.0)).round();
            let a = st.badge_alpha;

            // Temiz gölge
            rounded_rect(cr, px, py + 1.5, bw, bh, bh * 0.5);
            cr.set_source_rgba(0.0, 0.0, 0.0, (if st.light { 0.14 } else { 0.34 }) * a);
            let _ = cr.fill();

            // Stüdyo kapsülü (açık veya koyu tema)
            rounded_rect(cr, px, py, bw, bh, bh * 0.5);
            if st.light {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.96 * a);
            } else {
                cr.set_source_rgba(0.051, 0.051, 0.067, 0.94 * a);
            }
            let _ = cr.fill_preserve();
            if st.light {
                cr.set_source_rgba(0.82, 0.82, 0.86, 0.98 * a);
            } else {
                cr.set_source_rgba(0.22, 0.22, 0.27, 0.95 * a);
            }
            cr.set_line_width(1.0);
            let _ = cr.stroke();

            // Tıklamada hafif büyüyen durum noktası
            let click_boost = st
                .last_click
                .map(|t| (1.0 - now.duration_since(t).as_secs_f64() / 0.22).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            cr.set_source_rgba(dot_col.0, dot_col.1, dot_col.2, a);
            cr.arc(
                px + 11.0,
                py + bh * 0.5,
                2.7 + click_boost * 1.1,
                0.0,
                PI * 2.0,
            );
            let _ = cr.fill();

            // "Vyra" yazısı
            cr.select_font_face(
                "Inter",
                gtk::cairo::FontSlant::Normal,
                gtk::cairo::FontWeight::Bold,
            );
            cr.set_font_size(11.0);
            if st.light {
                cr.set_source_rgba(0.067, 0.067, 0.086, a);
            } else {
                cr.set_source_rgba(0.973, 0.980, 0.988, a);
            }
            cr.move_to(px + 19.0, py + 15.0);
            let _ = cr.show_text("Vyra");
        }
    }
}

fn ensure_window() -> Rc<RefCell<FxState>> {
    STATE.with(|slot| {
        if let Some(rc) = slot.borrow().as_ref() {
            return rc.clone();
        }
        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title("Vyra Overlay");
        win.set_decorated(false);
        win.set_resizable(true);
        win.set_accept_focus(false);
        win.set_focus_on_map(false);
        win.set_skip_taskbar_hint(true);
        win.set_skip_pager_hint(true);
        win.set_keep_above(true);
        win.set_app_paintable(true);
        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&win) {
            if let Some(visual) = screen.rgba_visual() {
                win.set_visual(Some(&visual));
            }
        }
        let area = gtk::DrawingArea::new();
        area.set_app_paintable(true);
        win.add(&area);

        win.connect_realize(apply_empty_input);
        win.connect_map(apply_empty_input);
        win.connect_size_allocate(|w, _| apply_empty_input(w));
        win.connect_configure_event(|w, _| {
            apply_empty_input(w);
            false
        });

        let init_s = vyra_core::settings::Settings::load();
        let rc = Rc::new(RefCell::new(FxState {
            win: win.clone(),
            area: area.clone(),
            mon: None,
            placed: (0, 0, 1920, 1080),
            visible: false,
            active: false,
            last_active: Instant::now(),
            last_click: None,
            cur: None,
            badge_pos: None,
            badge_alpha: 0.0,
            trail: Vec::with_capacity(64),
            ripples: Vec::with_capacity(8),
            tick_running: false,
            accent: init_s.accent_key().to_string(),
            light: init_s.theme_mode() == "light",
            hide_at: None,
        }));

        let rc_draw = rc.clone();
        area.connect_draw(move |da, cr| {
            let alloc = da.allocation();
            let mut st = rc_draw.borrow_mut();
            draw_frame(
                &mut st,
                cr,
                alloc.width().max(1) as f64,
                alloc.height().max(1) as f64,
            );
            gtk::glib::Propagation::Proceed
        });

        *slot.borrow_mut() = Some(rc.clone());
        rc
    })
}

fn ensure_tick(rc: &Rc<RefCell<FxState>>) {
    {
        let mut st = rc.borrow_mut();
        if st.tick_running {
            return;
        }
        st.tick_running = true;
    }
    let rc_t = rc.clone();
    // 120 Hz'e yakın akıcı çizim (~8-12 ms; Wayland frame clock ile senkron).
    gtk::glib::timeout_add_local(Duration::from_millis(12), move || {
        let mut st = rc_t.borrow_mut();
        let now = Instant::now();
        let timing = mode_timing();
        let idle_s = now.duration_since(st.last_active).as_secs_f64();
        if st.active && idle_s > timing.idle_fade {
            st.active = false;
        }
        let empty_fx =
            !st.active && st.trail.is_empty() && st.ripples.is_empty() && st.badge_alpha <= 0.03;
        let forced_hide = st.hide_at.is_some_and(|t| now >= t) || idle_s > timing.hide_after;
        if empty_fx || forced_hide {
            st.active = false;
            st.trail.clear();
            st.ripples.clear();
            st.cur = None;
            st.badge_pos = None;
            st.badge_alpha = 0.0;
            st.hide_at = None;
            if st.visible {
                st.win.hide();
                st.visible = false;
            }
            st.mon = None;
            st.tick_running = false;
            return gtk::glib::ControlFlow::Break;
        }
        if st.visible {
            st.area.queue_draw();
        }
        gtk::glib::ControlFlow::Continue
    });
}

/// Ana GTK iş parçacığında çağrılır:
/// `kind`: 0=move, 1=drag, 2=click, 3=start (yeni hamle başı — eski izi keser).
pub fn push_event(mon: Rect, gx: i32, gy: i32, kind: u8, btn: Option<String>) {
    let rc = ensure_window();
    let mut need_kwin_place: Option<Rect> = None;
    {
        let mut st = rc.borrow_mut();
        let now = Instant::now();
        let placed = placement_for(mon);
        if !st.visible || st.mon != Some(mon) {
            *PENDING_MON.lock().unwrap() = Some(mon);
            st.mon = Some(mon);
            st.placed = placed;
            st.trail.clear();
            let (px, py, pw, ph) = placed;
            st.win.set_default_size(pw.max(1), ph.max(1));
            st.win.resize(pw.max(1), ph.max(1));
            st.win.move_(px, py);
            st.win.show_all();
            apply_empty_input(&st.win);
            st.visible = true;
            need_kwin_place = Some(placed);
        }

        let (ox, oy) = ACTUAL_ORIGIN
            .lock()
            .unwrap()
            .and_then(|(m, o)| (m == mon).then_some(o))
            .unwrap_or((st.placed.0, st.placed.1));
        let x = (gx - ox) as f64;
        let y = (gy - oy) as f64;

        match kind {
            3 => {
                // Yeni hamle başı: önceki hamleden kalan kuyruğu birleştirme (sıfır ışınlanma çizgisi!).
                st.trail.clear();
                st.cur = Some((x, y));
                if st.badge_pos.is_none() {
                    st.badge_pos = Some((x, y));
                }
                st.trail.push(TrailPt {
                    x,
                    y,
                    t: now,
                    drag: false,
                });
            }
            0 | 1 => {
                // Zaman boşluğu (>110 ms) veya ani sıçrama (>260 px) varsa yeni şerit başlat.
                if let Some(last) = st.trail.last() {
                    let gap_ms = now.duration_since(last.t).as_millis();
                    let jump = (x - last.x).hypot(y - last.y);
                    if gap_ms > 110 || jump > 260.0 {
                        st.trail.clear();
                    }
                }
                st.cur = Some((x, y));
                if st.badge_pos.is_none() {
                    st.badge_pos = Some((x, y));
                }
                // Aynı piksele yığılan tekrarları atla (şerit vektörlerini temiz tutar).
                let dup = st
                    .trail
                    .last()
                    .is_some_and(|p| (x - p.x).hypot(y - p.y) < 1.5);
                if !dup {
                    st.trail.push(TrailPt {
                        x,
                        y,
                        t: now,
                        drag: kind == 1,
                    });
                    if st.trail.len() > 48 {
                        st.trail.remove(0);
                    }
                }
            }
            _ => {
                let b = btn.as_deref().unwrap_or("left");
                let right = b == "right";
                st.cur = Some((x, y));
                if st.badge_pos.is_none() {
                    st.badge_pos = Some((x, y));
                }
                st.last_click = Some(now);
                st.ripples.push(Ripple {
                    x,
                    y,
                    t: now,
                    right,
                });
                if b == "double" {
                    st.ripples.push(Ripple {
                        x,
                        y,
                        t: now + Duration::from_millis(75),
                        right: false,
                    });
                }
            }
        }
        st.active = true;
        st.last_active = now;
        st.hide_at = None;
        st.area.queue_draw();
    }
    ensure_tick(&rc);

    if let Some((px, py, pw, ph)) = need_kwin_place {
        std::thread::spawn(move || {
            for delay in [0u64, 30, 90] {
                if delay > 0 {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                let matched = ACTUAL_ORIGIN.lock().unwrap().is_some_and(|(m, (ox, oy))| {
                    m == mon && (ox - px).abs() <= 4 && (oy - py).abs() <= 48
                });
                if delay > 0 && matched {
                    break;
                }
                crate::kwin::position_overlay(px, py, pw, ph);
                gtk::glib::idle_add_once(|| {
                    STATE.with(|slot| {
                        if let Some(rc) = slot.borrow().as_ref() {
                            let st = rc.borrow();
                            if st.visible {
                                apply_empty_input(&st.win);
                            }
                        }
                    });
                });
            }
        });
    }
}

/// İş bitince veya kullanıcı fareye dokununca katmanı yumuşakça gizler.
pub fn finish(yielded: bool) {
    STATE.with(|slot| {
        let Some(rc) = slot.borrow().as_ref().cloned() else {
            return;
        };
        {
            let mut st = rc.borrow_mut();
            st.active = false;
            if yielded {
                st.trail.clear();
            }
            st.hide_at =
                Some(Instant::now() + Duration::from_millis(if yielded { 180 } else { 320 }));
            if st.visible {
                st.area.queue_draw();
            }
        }
        ensure_tick(&rc);
    });
}

/// Katmanı anında kapatır (%0 CPU/GPU).
pub fn hide_now() {
    STATE.with(|slot| {
        let Some(rc) = slot.borrow().as_ref().cloned() else {
            return;
        };
        let mut st = rc.borrow_mut();
        st.active = false;
        st.trail.clear();
        st.ripples.clear();
        st.cur = None;
        st.badge_pos = None;
        st.badge_alpha = 0.0;
        st.hide_at = None;
        st.mon = None;
        if st.visible {
            st.win.hide();
            st.visible = false;
        }
    });
}

/// Tema rengi değiştiğinde katman paletini anında günceller.
pub fn set_accent(accent: String) {
    STATE.with(|slot| {
        if let Some(rc) = slot.borrow().as_ref() {
            let mut st = rc.borrow_mut();
            st.accent = accent;
            if st.visible {
                st.area.queue_draw();
            }
        }
    });
}

/// Açık/koyu tema değiştiğinde katman görünümünü anında günceller.
pub fn set_light(light: bool) {
    STATE.with(|slot| {
        if let Some(rc) = slot.borrow().as_ref() {
            let mut st = rc.borrow_mut();
            st.light = light;
            if st.visible {
                st.area.queue_draw();
            }
        }
    });
}
