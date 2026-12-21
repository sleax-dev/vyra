//! Linux bedeni: giriş `uinput` ile (ydotool yok), düzen-bilinçli yazma `xkbcommon` ile,
//! ekran ağacı AT-SPI ile, monitör seçimi ve pencere hizalama KDE/KWin ile.
use evdev::{
    uinput::VirtualDevice, AbsInfo, AbsoluteAxisCode, AbsoluteAxisEvent, AttributeSet, KeyCode,
    KeyEvent, RelativeAxisCode, RelativeAxisEvent, UinputAbsSetup,
};
use std::{sync::Mutex, thread::sleep, time::Duration};
use vyra_core::body::{parse_combo, Body, BodyResult, Button, Dir, Monitor, Node, Shot, Target};
use vyra_core::LockExt;
use xkbcommon::xkb;

const ABS_MAX: i32 = 65535;

/// Ekranın (tüm monitörlerin) sınır kutusu: sol üst x, y, genişlik, yükseklik.
pub type Bounds = (i32, i32, i32, i32);

pub struct LinuxBody {
    kbd: Mutex<VirtualDevice>,
    ptr: Mutex<VirtualDevice>,
    wheel: Mutex<VirtualDevice>,
    /// Önceden indekslenmiş karakter → (tuş, modifier) haritası (O(1) yazma; keymap her harfte taranmaz).
    char_map: std::collections::HashMap<char, (KeyCode, Vec<KeyCode>)>,
    /// Önbellekli ekran sınır kutusu (monitör değişince en geç 3 sn içinde yenilenir).
    bounds: Mutex<(std::time::Instant, Bounds)>,
    /// Son bilinen imleç konumu (`balanced`/`deliberate` modlarında akıcı imleç hareketi için).
    last_pos: Mutex<Option<(i32, i32)>>,
    /// Son `snapshot`taki öğe numarası → tıklama merkezi.
    centers: Mutex<crate::a11y::Centers>,
}

fn io<T>(r: std::io::Result<T>) -> BodyResult<T> {
    r.map_err(|e| {
        format!("uinput: {e} (/dev/uinput erişimi için kullanıcıyı `input` grubuna ekle)")
    })
}

impl LinuxBody {
    pub fn new() -> BodyResult<Self> {
        let bounds = screen_bounds()?;
        let mut keys = AttributeSet::<KeyCode>::new();
        for c in 1..=248u16 {
            keys.insert(KeyCode::new(c));
        }
        let kbd = io(VirtualDevice::builder()
            .and_then(|b| b.name("vyra-klavye").with_keys(&keys))
            .and_then(|b| b.build()))?;

        let mut btn = AttributeSet::<KeyCode>::new();
        for b in [KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT, KeyCode::BTN_MIDDLE] {
            btn.insert(b);
        }
        let ax = |c| UinputAbsSetup::new(c, AbsInfo::new(1, 0, ABS_MAX, 0, 0, 0));
        let ptr = io(VirtualDevice::builder()
            .and_then(|b| b.name("vyra-imlec").with_keys(&btn))
            .and_then(|b| b.with_absolute_axis(&ax(AbsoluteAxisCode::ABS_X)))
            .and_then(|b| b.with_absolute_axis(&ax(AbsoluteAxisCode::ABS_Y)))
            .and_then(|b| b.build()))?;

        let mut rel = AttributeSet::<RelativeAxisCode>::new();
        for a in [
            RelativeAxisCode::REL_X,
            RelativeAxisCode::REL_Y,
            RelativeAxisCode::REL_WHEEL,
            RelativeAxisCode::REL_HWHEEL,
        ] {
            rel.insert(a);
        }
        let wheel = io(VirtualDevice::builder()
            .and_then(|b| b.name("vyra-tekerlek").with_keys(&btn))
            .and_then(|b| b.with_relative_axes(&rel))
            .and_then(|b| b.build()))?;

        let (layout, variant) = keyboard_layout();
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &ctx,
            "",
            "",
            &layout,
            &variant,
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| format!("klavye düzeni derlenemedi: {layout} {variant}"))?;
        let char_map = build_char_map(&keymap);
        sleep(Duration::from_millis(300));
        Ok(Self {
            kbd: Mutex::new(kbd),
            ptr: Mutex::new(ptr),
            wheel: Mutex::new(wheel),
            char_map,
            bounds: Mutex::new((std::time::Instant::now(), bounds)),
            last_pos: Mutex::new(None),
            centers: Mutex::new(Default::default()),
        })
    }

    fn current_bounds(&self) -> Bounds {
        let mut g = self.bounds.lock_safe();
        if g.0.elapsed() >= Duration::from_secs(2) {
            if let Ok(b) = screen_bounds() {
                *g = (std::time::Instant::now(), b);
            } else {
                g.0 = std::time::Instant::now();
            }
        }
        g.1
    }

    fn press(&self, codes: &[KeyCode], mods: &[KeyCode]) -> BodyResult<()> {
        let prof = speed_profile();
        let mut d = self.kbd.lock_safe();
        // Basılı tuşlar izlenir: yarıda hata olursa hepsi bırakılır (modifier takılı kalmasın).
        let mut held: Vec<KeyCode> = Vec::new();
        let run = (|| -> BodyResult<()> {
            for m in mods {
                io(d.emit(&[*KeyEvent::new(*m, 1)]))?;
                held.push(*m);
            }
            for c in codes {
                io(d.emit(&[*KeyEvent::new(*c, 1)]))?;
                held.push(*c);
                sleep(Duration::from_millis(prof.key_hold_ms));
                io(d.emit(&[*KeyEvent::new(*c, 0)]))?;
                held.pop();
            }
            for m in mods.iter().rev() {
                io(d.emit(&[*KeyEvent::new(*m, 0)]))?;
                held.pop();
            }
            Ok(())
        })();
        if run.is_err() {
            for k in release_order(&held) {
                let _ = d.emit(&[*KeyEvent::new(k, 0)]);
            }
        }
        sleep(Duration::from_millis(prof.key_gap_ms));
        run
    }

    /// Yalnız imleci taşır (tıklamaz); geliştirme ve test için.
    pub fn click_move_only(&self, x: i32, y: i32) -> BodyResult<()> {
        self.move_raw(x, y)
    }

    fn move_raw(&self, x: i32, y: i32) -> BodyResult<()> {
        let (bx, by, bw, bh) = self.current_bounds();
        let ax =
            ((x - bx).clamp(0, bw - 1) as i64 * ABS_MAX as i64 / (bw - 1).max(1) as i64) as i32;
        let ay =
            ((y - by).clamp(0, bh - 1) as i64 * ABS_MAX as i64 / (bh - 1).max(1) as i64) as i32;
        let mut d = self.ptr.lock_safe();
        io(d.emit(&[
            *AbsoluteAxisEvent::new(AbsoluteAxisCode::ABS_X, ax),
            *AbsoluteAxisEvent::new(AbsoluteAxisCode::ABS_Y, ay),
        ]))?;
        *self.last_pos.lock_safe() = Some((x, y));
        Ok(())
    }

    /// Seçili işlem hızına ve canlı imleç efektine (`cursor_fx`) göre imleci taşır:
    /// - Gerçek işletim sistemi imleç konumundan (`KWin cursorPos`) başlar → ışınlanma yok.
    /// - `cursor_fx` açıkken: mesafeye uyarlı 133–166 Hz organik Bézier süzülme + katman telemetrisi + dokununca iptal.
    /// - `cursor_fx` kapalıyken: hız profiline göre hızlı hareket (`fast` anında).
    fn move_to(&self, x: i32, y: i32) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let prof = speed_profile();
        let t0 = vyra_core::cursor_fx::mark_action_start();
        let prev = vyra_core::cursor_fx::read_cursor_pos().or_else(|| *self.last_pos.lock_safe());

        if fx {
            let start = prev.unwrap_or_else(|| {
                let (bx, by, bw, bh) = self.current_bounds();
                let sx = (x - 120).clamp(bx + 16, bx + bw - 16);
                let sy = (y - 60).clamp(by + 16, by + bh - 16);
                (sx, sy)
            });
            let dist = ((x - start.0).abs() + (y - start.1).abs()) as usize;
            if dist > 6 {
                let mode = vyra_core::settings::Settings::load();
                let (pts, step_ms) = crate::plan_glide(start, (x, y), mode.speed_mode());
                vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Start {
                    x: start.0,
                    y: start.1,
                });
                for (ix, iy) in pts {
                    if vyra_core::cursor_fx::yielded_since(t0) {
                        return Err("Kullanıcı fareye dokundu; işlem durduruldu.".into());
                    }
                    self.move_raw(ix, iy)?;
                    vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Move {
                        x: ix,
                        y: iy,
                    });
                    if step_ms > 0 {
                        sleep(Duration::from_millis(step_ms));
                    }
                }
                vyra_core::cursor_fx::write_cursor_pos(x, y);
                return Ok(());
            }
            if vyra_core::cursor_fx::yielded_since(t0) {
                return Err("Kullanıcı fareye dokundu; işlem durduruldu.".into());
            }
            self.move_raw(x, y)?;
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Start { x, y });
            vyra_core::cursor_fx::write_cursor_pos(x, y);
            return Ok(());
        }

        if prof.glide_steps > 1 {
            if let Some(start) = prev {
                let dist = ((x - start.0).abs() + (y - start.1).abs()) as usize;
                if dist > 16 {
                    for (ix, iy) in crate::glide_points(start, (x, y), prof.glide_steps) {
                        self.move_raw(ix, iy)?;
                        if prof.glide_step_ms > 0 {
                            sleep(Duration::from_millis(prof.glide_step_ms));
                        }
                    }
                    vyra_core::cursor_fx::write_cursor_pos(x, y);
                    return Ok(());
                }
            }
        }
        self.move_raw(x, y)?;
        vyra_core::cursor_fx::write_cursor_pos(x, y);
        Ok(())
    }

    fn button(&self, b: KeyCode) -> BodyResult<()> {
        let hold = speed_profile().click_hold_ms;
        let mut d = self.ptr.lock_safe();
        io(d.emit(&[*KeyEvent::new(b, 1)]))?;
        sleep(Duration::from_millis(hold));
        io(d.emit(&[*KeyEvent::new(b, 0)]))
    }

    /// Klavye düzeninde olmayan karakterler (emoji, sembol) veya uzun metin hızlı yapıştırma için pano (`wl-copy` → `xclip`).
    fn paste_chunk(&self, text: &str) -> BodyResult<()> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let copy_with = |prog: &str, args: &[&str]| -> Result<(), String> {
            let mut child = Command::new(prog)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("{prog} başlatılamadı: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(text.as_bytes())
                    .map_err(|e| e.to_string())?;
            }
            let st = child.wait().map_err(|e| e.to_string())?;
            st.success()
                .then_some(())
                .ok_or_else(|| format!("{prog} başarısız"))
        };
        copy_with("wl-copy", &[]).or_else(|_| copy_with("xclip", &["-selection", "clipboard"]))?;
        sleep(Duration::from_millis(25));
        self.press(&[KeyCode::KEY_V], &[KeyCode::KEY_LEFTCTRL])
    }

    /// 1–3 monitör varsa her birini ayrı net kare olarak (sıfır siyah boşluk), 4+ monitörde birleşik genel görünüm döner.
    fn capture_all(&self, ms: &[Monitor]) -> BodyResult<Vec<Shot>> {
        let bounds = self.current_bounds();
        if !ms.is_empty() && ms.len() <= 3 {
            let regions: Vec<(String, Bounds)> = ms
                .iter()
                .map(|m| (m.name.clone(), (m.x, m.y, m.width, m.height)))
                .collect();
            return crate::shot::capture_many(bounds, &regions);
        }
        Ok(vec![crate::shot::capture_region(bounds, None, None)?])
    }

    fn lookup_char(&self, ch: char) -> Option<(KeyCode, Vec<KeyCode>)> {
        self.char_map.get(&ch).cloned()
    }
}

/// XKB klavye düzeninden tüm yazılabilir karakterleri bir kez O(1) haritaya çıkarır.
fn build_char_map(km: &xkb::Keymap) -> std::collections::HashMap<char, (KeyCode, Vec<KeyCode>)> {
    let mut map = std::collections::HashMap::with_capacity(256);
    for kc in km.min_keycode().raw()..=km.max_keycode().raw() {
        let key = xkb::Keycode::new(kc);
        if kc < 8 || km.num_layouts_for_key(key) == 0 {
            continue;
        }
        for level in 0..km.num_levels_for_key(key, 0) {
            let mods = match level {
                0 => vec![],
                1 => vec![KeyCode::KEY_LEFTSHIFT],
                2 => vec![KeyCode::KEY_RIGHTALT],
                3 => vec![KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_RIGHTALT],
                _ => continue,
            };
            for &sym in km.key_get_syms_by_level(key, 0, level) {
                let u = xkb::keysym_to_utf32(sym);
                if u != 0 {
                    if let Some(ch) = char::from_u32(u) {
                        map.entry(ch)
                            .or_insert_with(|| (KeyCode::new((kc - 8) as u16), mods.clone()));
                    }
                }
            }
        }
    }
    map
}

#[derive(Clone, Copy, Debug)]
struct SpeedProfile {
    glide_steps: usize,
    glide_step_ms: u64,
    pre_click_ms: u64,
    click_hold_ms: u64,
    double_gap_ms: u64,
    key_hold_ms: u64,
    key_gap_ms: u64,
    drag_step_ms: u64,
}

/// Üç işlem hızı profili (`fast`, `balanced`, `deliberate`): HEPSİ hızlı ve akıcıdır;
/// fark, imleç süzülmesi ve karmaşık arayüzler için yerleşme payındadır (500 ms önbellekli).
fn speed_profile() -> SpeedProfile {
    static CACHE: Mutex<Option<(std::time::Instant, SpeedProfile)>> = Mutex::new(None);
    let mut c = CACHE.lock_safe();
    if let Some((t, p)) = *c {
        if t.elapsed() < Duration::from_millis(500) {
            return p;
        }
    }
    let mode = vyra_core::settings::Settings::load();
    let p = match mode.speed_mode() {
        "deliberate" => SpeedProfile {
            glide_steps: 10,
            glide_step_ms: 10,
            pre_click_ms: 24,
            click_hold_ms: 22,
            double_gap_ms: 56,
            key_hold_ms: 5,
            key_gap_ms: 4,
            drag_step_ms: 12,
        },
        "balanced" => SpeedProfile {
            glide_steps: 4,
            glide_step_ms: 7,
            pre_click_ms: 16,
            click_hold_ms: 18,
            double_gap_ms: 46,
            key_hold_ms: 4,
            key_gap_ms: 3,
            drag_step_ms: 9,
        },
        _ => SpeedProfile {
            glide_steps: 1,
            glide_step_ms: 0,
            pre_click_ms: 10,
            click_hold_ms: 16,
            double_gap_ms: 40,
            key_hold_ms: 2,
            key_gap_ms: 2,
            drag_step_ms: 7,
        },
    };
    *c = Some((std::time::Instant::now(), p));
    p
}

/// Fiziksel klavyelerde herhangi bir penceredeyken 800 ms içinde iki kez `Esc` basılmasını pasif izler
/// (aygıtı kilitlemez/çalmaz; `input` grubu yoksa sessizce çıkar). Skydive'daki küresel acil durdurma.
pub fn watch_double_esc(on_stop: impl Fn() + Send + Sync + 'static) {
    let cb = std::sync::Arc::new(on_stop);
    let last_esc = std::sync::Arc::new(Mutex::new(None::<std::time::Instant>));
    let mut watched = 0usize;
    for (_path, mut dev) in evdev::enumerate() {
        let name = dev.name().unwrap_or("").to_lowercase();
        if name.starts_with("vyra-") {
            continue;
        }
        let has_esc = dev
            .supported_keys()
            .is_some_and(|ks| ks.contains(KeyCode::KEY_ESC));
        if !has_esc {
            continue;
        }
        watched += 1;
        let cb = cb.clone();
        let last_esc = last_esc.clone();
        std::thread::spawn(move || {
            while let Ok(events) = dev.fetch_events() {
                for ev in events {
                    if let evdev::EventSummary::Key(_, KeyCode::KEY_ESC, 1) = ev.destructure() {
                        let now = std::time::Instant::now();
                        let fire = {
                            let mut g = last_esc.lock_safe();
                            let hit = g.is_some_and(|prev| {
                                now.duration_since(prev) <= Duration::from_millis(800)
                            });
                            *g = if hit { None } else { Some(now) };
                            hit
                        };
                        if fire {
                            cb();
                        }
                    }
                }
            }
        });
    }
    if watched > 0 && std::env::var_os("VYRA_LOG").is_some() {
        eprintln!("[vyra] küresel Esc+Esc acil durdurma etkin ({watched} klavye)");
    }
}

/// Fiziksel fareleri (Vyra'nın kendi `vyra-imlec`/`vyra-tekerlek` sanal aygıtlarını hariç tutarak)
/// pasif izler; kullanıcı gerçek faresini ≥28 birim oynattığında veya tıkladığında `on_touch` çağrılır.
pub fn watch_user_mouse(on_touch: impl Fn() + Send + Sync + 'static) {
    let cb = std::sync::Arc::new(on_touch);
    let mut watched = 0usize;
    for (_path, mut dev) in evdev::enumerate() {
        let name = dev.name().unwrap_or("").to_lowercase();
        if name.starts_with("vyra-") || name.contains("ydotoold") || name.contains("autoscroll") {
            continue;
        }
        let has_rel = dev.supported_relative_axes().is_some_and(|ax| {
            ax.contains(RelativeAxisCode::REL_X) && ax.contains(RelativeAxisCode::REL_Y)
        });
        if !has_rel {
            continue;
        }
        watched += 1;
        let cb = cb.clone();
        std::thread::spawn(move || {
            let mut acc: i32 = 0;
            let mut win = std::time::Instant::now();
            let mut last_fire = std::time::Instant::now() - Duration::from_secs(2);
            while let Ok(events) = dev.fetch_events() {
                let now = std::time::Instant::now();
                if now.duration_since(win) > Duration::from_millis(320) {
                    acc = 0;
                    win = now;
                }
                let mut touched = false;
                for ev in events {
                    match ev.destructure() {
                        evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, v)
                        | evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, v) => {
                            acc = acc.saturating_add(v.abs());
                            if acc >= 65 {
                                touched = true;
                            }
                        }
                        evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 1)
                        | evdev::EventSummary::Key(_, KeyCode::BTN_RIGHT, 1)
                        | evdev::EventSummary::Key(_, KeyCode::BTN_MIDDLE, 1) => {
                            touched = true;
                        }
                        _ => {}
                    }
                }
                if touched && now.duration_since(last_fire) > Duration::from_millis(350) {
                    acc = 0;
                    last_fire = now;
                    cb();
                }
            }
        });
    }
    if watched > 0 && std::env::var_os("VYRA_LOG").is_some() {
        eprintln!("[vyra] fiziksel fare dokunuş izleyici etkin ({watched} fare)");
    }
}

/// Fiziksel bir cihazda **sol düğmeye basılışını** (fare ya da dokunmatik yüzey tıklaması) izler; hareket sayılmaz.
/// Onay kartı bunu kullanır. Sanal aygıtlar (`BUS_VIRTUAL`: uinput/ydotool/başka araçlar) ve Vyra'nın kendi
/// `vyra-*` aygıtları dışlanır; böylece yazılımla üretilen tıklama basış sayılmaz. İzlenen aygıt sayısını döndürür.
pub fn watch_user_press(on_press: impl Fn() + Send + Sync + 'static) -> usize {
    let cb = std::sync::Arc::new(on_press);
    let mut watched = 0usize;
    for (_path, mut dev) in evdev::enumerate() {
        let name = dev.name().unwrap_or("").to_lowercase();
        let virtual_bus = dev.input_id().bus_type() == evdev::BusType::BUS_VIRTUAL;
        let has_left = dev
            .supported_keys()
            .is_some_and(|k| k.contains(KeyCode::BTN_LEFT));
        if virtual_bus || name.starts_with("vyra-") || name.contains("ydotoold") || !has_left {
            continue;
        }
        watched += 1;
        let cb = cb.clone();
        std::thread::spawn(move || {
            while let Ok(events) = dev.fetch_events() {
                for ev in events {
                    if matches!(
                        ev.destructure(),
                        evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 1)
                    ) {
                        cb();
                    }
                }
            }
        });
    }
    watched
}

/// Yarıda kalan bir basışta bırakılacak tuşlar: basılış sırasının tersi (önce tuş, sonra modifier).
fn release_order(held: &[KeyCode]) -> Vec<KeyCode> {
    held.iter().rev().copied().collect()
}

/// Düzen: VYRA_KB_LAYOUT, KDE (`kxkbrc`), `XKB_DEFAULT_LAYOUT`, yoksa `us`.
fn keyboard_layout() -> (String, String) {
    if let Ok(l) = std::env::var("VYRA_KB_LAYOUT") {
        let mut p = l.splitn(2, ':');
        return (
            p.next().unwrap_or("us").into(),
            p.next().unwrap_or("").into(),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(s) = std::fs::read_to_string(std::path::Path::new(&home).join(".config/kxkbrc")) {
            let get = |k: &str| {
                s.lines()
                    .find_map(|l| l.strip_prefix(&format!("{k}=")))
                    .map(|v| v.split(',').next().unwrap_or("").to_string())
            };
            if let Some(l) = get("LayoutList").filter(|l| !l.is_empty()) {
                return (l, get("VariantList").unwrap_or_default());
            }
        }
    }
    if let Ok(o) = std::process::Command::new("localectl")
        .arg("status")
        .output()
    {
        let s = String::from_utf8_lossy(&o.stdout);
        let get = |k: &str| {
            s.lines()
                .find_map(|l| l.trim().strip_prefix(k))
                .map(|v| v.trim().split(',').next().unwrap_or("").to_string())
        };
        if let Some(l) = get("X11 Layout:").filter(|l| !l.is_empty() && l != "(unset)") {
            return (
                l,
                get("X11 Variant:")
                    .filter(|v| v != "(unset)")
                    .unwrap_or_default(),
            );
        }
    }
    (
        std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_else(|_| "us".into()),
        String::new(),
    )
}

/// Etkin monitörler listesi (3 sn önbellekli): KDE (`kscreen-doctor`), Hyprland (`hyprctl`),
/// Sway (`swaymsg`), X11 (`xrandr`) sırasıyla denenir.
pub fn list_monitors() -> BodyResult<Vec<Monitor>> {
    static CACHE: Mutex<Option<(std::time::Instant, Vec<Monitor>)>> = Mutex::new(None);
    {
        let c = CACHE.lock_safe();
        if let Some((t, ref ms)) = *c {
            if t.elapsed() < Duration::from_secs(3) && !ms.is_empty() {
                return Ok(ms.clone());
            }
        }
    }
    let ms = try_kscreen()
        .or_else(|_| try_hyprctl_monitors())
        .or_else(|_| try_sway_monitors())
        .or_else(|_| try_xrandr_monitors())
        .map_err(|_| {
            "monitörler okunamadı (kscreen-doctor, hyprctl, swaymsg veya xrandr gerekir)"
                .to_string()
        })?;
    *CACHE.lock_safe() = Some((std::time::Instant::now(), ms.clone()));
    Ok(ms)
}

fn try_kscreen() -> BodyResult<Vec<Monitor>> {
    let out = std::process::Command::new("kscreen-doctor")
        .arg("-j")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("kscreen-doctor başarısız".into());
    }
    monitors_from_kscreen(&String::from_utf8_lossy(&out.stdout))
}

fn try_hyprctl_monitors() -> BodyResult<Vec<Monitor>> {
    let out = std::process::Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("hyprctl başarısız".into());
    }
    monitors_from_hyprctl(&String::from_utf8_lossy(&out.stdout))
}

fn try_sway_monitors() -> BodyResult<Vec<Monitor>> {
    let out = std::process::Command::new("swaymsg")
        .args(["-t", "get_outputs"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("swaymsg başarısız".into());
    }
    monitors_from_sway(&String::from_utf8_lossy(&out.stdout))
}

fn try_xrandr_monitors() -> BodyResult<Vec<Monitor>> {
    let out = std::process::Command::new("xrandr")
        .arg("--query")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("xrandr başarısız".into());
    }
    monitors_from_xrandr(&String::from_utf8_lossy(&out.stdout))
}

pub fn monitors_from_hyprctl(json: &str) -> BodyResult<Vec<Monitor>> {
    let arr: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for o in arr {
        if o["disabled"].as_bool() == Some(true) {
            continue;
        }
        let sc = o["scale"].as_f64().unwrap_or(1.0).max(0.1);
        let name = o["name"].as_str().unwrap_or("Ekran").to_string();
        let x = o["x"].as_i64().unwrap_or(0) as i32;
        let y = o["y"].as_i64().unwrap_or(0) as i32;
        let w = (o["width"].as_f64().unwrap_or(0.0) / sc).round() as i32;
        let h = (o["height"].as_f64().unwrap_or(0.0) / sc).round() as i32;
        if w <= 0 || h <= 0 {
            continue;
        }
        // Hyprland transform 1/3/5/7 = 90°/270° dikey döndürme.
        let rot = matches!(o["transform"].as_i64().unwrap_or(0), 1 | 3 | 5 | 7);
        let (width, height) = if rot { (h, w) } else { (w, h) };
        let primary = o["focused"].as_bool() == Some(true);
        out.push(Monitor {
            name,
            x,
            y,
            width,
            height,
            primary,
        });
    }
    if out.is_empty() {
        return Err("etkin ekran bulunamadı".into());
    }
    if !out.iter().any(|m| m.primary) {
        out[0].primary = true;
    }
    Ok(out)
}

pub fn monitors_from_sway(json: &str) -> BodyResult<Vec<Monitor>> {
    let arr: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for o in arr {
        if o["active"].as_bool() != Some(true) {
            continue;
        }
        let name = o["name"].as_str().unwrap_or("Ekran").to_string();
        let r = &o["rect"];
        let x = r["x"].as_i64().unwrap_or(0) as i32;
        let y = r["y"].as_i64().unwrap_or(0) as i32;
        let width = r["width"].as_i64().unwrap_or(0) as i32;
        let height = r["height"].as_i64().unwrap_or(0) as i32;
        if width <= 0 || height <= 0 {
            continue;
        }
        let primary = o["focused"].as_bool() == Some(true);
        out.push(Monitor {
            name,
            x,
            y,
            width,
            height,
            primary,
        });
    }
    if out.is_empty() {
        return Err("etkin ekran bulunamadı".into());
    }
    if !out.iter().any(|m| m.primary) {
        out[0].primary = true;
    }
    Ok(out)
}

/// `xrandr --query` çıktısından bağlı ekranları ayırır (örn. `DP-2 connected primary 1920x1080+1080+0`).
pub fn monitors_from_xrandr(text: &str) -> BodyResult<Vec<Monitor>> {
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.contains(" connected") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some(&name) = parts.first() else { continue };
        let primary = parts.contains(&"primary");
        let geom = parts.iter().find(|p| p.contains('x') && p.contains('+'));
        let Some(&g) = geom else { continue };
        let (wh, xy) = match g.split_once('+') {
            Some(pair) => pair,
            None => continue,
        };
        let (w_s, h_s) = match wh.split_once('x') {
            Some(pair) => pair,
            None => continue,
        };
        let (x_s, y_s) = match xy.split_once('+') {
            Some(pair) => pair,
            None => continue,
        };
        let (Ok(width), Ok(height), Ok(x), Ok(y)) = (
            w_s.parse::<i32>(),
            h_s.parse::<i32>(),
            x_s.parse::<i32>(),
            y_s.parse::<i32>(),
        ) else {
            continue;
        };
        if width > 0 && height > 0 {
            out.push(Monitor {
                name: name.to_string(),
                x,
                y,
                width,
                height,
                primary,
            });
        }
    }
    if out.is_empty() {
        return Err("xrandr etkin ekran bulamadı".into());
    }
    if !out.iter().any(|m| m.primary) {
        out[0].primary = true;
    }
    Ok(out)
}

pub fn monitors_from_kscreen(json: &str) -> BodyResult<Vec<Monitor>> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut list: Vec<(i64, Monitor)> = vec![];
    for o in v["outputs"].as_array().ok_or("çıktı yok")? {
        if o["enabled"] != true {
            continue;
        }
        let sc = o["scale"].as_f64().unwrap_or(1.0).max(0.1);
        let name = o["name"].as_str().unwrap_or("Ekran").to_string();
        let x = o["pos"]["x"].as_i64().unwrap_or(0) as i32;
        let y = o["pos"]["y"].as_i64().unwrap_or(0) as i32;
        let width = (o["size"]["width"].as_f64().unwrap_or(0.0) / sc) as i32;
        let height = (o["size"]["height"].as_f64().unwrap_or(0.0) / sc) as i32;
        let prio = o["priority"].as_i64().unwrap_or(99);
        if width <= 0 || height <= 0 {
            continue;
        }
        list.push((
            prio,
            Monitor {
                name,
                x,
                y,
                width,
                height,
                primary: prio == 1,
            },
        ));
    }
    if list.is_empty() {
        return Err("etkin ekran bulunamadı".into());
    }
    list.sort_by_key(|(p, m)| (*p, m.x, m.y));
    let mut out: Vec<Monitor> = list.into_iter().map(|(_, m)| m).collect();
    if !out.iter().any(|m| m.primary) {
        out[0].primary = true;
    }
    Ok(out)
}

/// Ekran sınır kutusu: VYRA_SCREEN="x,y,w,h", sonra önbellekli `list_monitors()`.
fn screen_bounds() -> BodyResult<Bounds> {
    if let Ok(s) = std::env::var("VYRA_SCREEN") {
        let v: Vec<i32> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if let [x, y, w, h] = v[..] {
            return Ok((x, y, w, h));
        }
    }
    let ms = list_monitors()
        .map_err(|_| "ekran düzeni okunamadı: VYRA_SCREEN=x,y,w,h ver".to_string())?;
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for m in ms {
        x0 = x0.min(m.x);
        y0 = y0.min(m.y);
        x1 = x1.max(m.x + m.width);
        y1 = y1.max(m.y + m.height);
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("etkin ekran bulunamadı".into());
    }
    Ok((x0, y0, x1 - x0, y1 - y0))
}

pub fn bounds_from_kscreen(json: &str) -> BodyResult<Bounds> {
    let ms = monitors_from_kscreen(json)?;
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for m in ms {
        x0 = x0.min(m.x);
        y0 = y0.min(m.y);
        x1 = x1.max(m.x + m.width);
        y1 = y1.max(m.y + m.height);
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("etkin ekran bulunamadı".into());
    }
    Ok((x0, y0, x1 - x0, y1 - y0))
}

/// İstenen ekran adına (ya da `"auto"`/`"all"`/`"sol"`/`"sag"`/`"primary"`) göre kırpılacak monitörü seçer.
pub fn resolve_monitor<'a>(
    ms: &'a [Monitor],
    req: &str,
    active_output: Option<&str>,
) -> Option<&'a Monitor> {
    if ms.is_empty() {
        return None;
    }
    let r = req.trim().to_lowercase();
    if r == "all" || r == "tümü" || r == "hepsi" {
        return None;
    }
    if r.is_empty() || r == "auto" || r == "active" || r == "etkin" {
        if let Some(act) = active_output.filter(|s| !s.is_empty()) {
            if let Some(m) = ms.iter().find(|m| m.name.eq_ignore_ascii_case(act)) {
                return Some(m);
            }
        }
        return ms.iter().find(|m| m.primary).or_else(|| ms.first());
    }
    if let Some(m) = ms.iter().find(|m| m.name.eq_ignore_ascii_case(&r)) {
        return Some(m);
    }
    match r.as_str() {
        "primary" | "ana" | "main" => ms.iter().find(|m| m.primary).or_else(|| ms.first()),
        "left" | "sol" => ms.iter().min_by_key(|m| m.x),
        "right" | "sag" | "sağ" => ms.iter().max_by_key(|m| m.x),
        _ => ms.iter().find(|m| m.name.to_lowercase().contains(&r)),
    }
}

fn named_key(name: &str) -> Option<KeyCode> {
    let n = name.to_lowercase();
    let k = match n.as_str() {
        "enter" | "return" => KeyCode::KEY_ENTER,
        "tab" => KeyCode::KEY_TAB,
        "esc" | "escape" => KeyCode::KEY_ESC,
        "space" => KeyCode::KEY_SPACE,
        "backspace" => KeyCode::KEY_BACKSPACE,
        "delete" | "del" => KeyCode::KEY_DELETE,
        "up" => KeyCode::KEY_UP,
        "down" => KeyCode::KEY_DOWN,
        "left" => KeyCode::KEY_LEFT,
        "right" => KeyCode::KEY_RIGHT,
        "home" => KeyCode::KEY_HOME,
        "end" => KeyCode::KEY_END,
        "pageup" => KeyCode::KEY_PAGEUP,
        "pagedown" => KeyCode::KEY_PAGEDOWN,
        "ctrl" | "control" => KeyCode::KEY_LEFTCTRL,
        "shift" => KeyCode::KEY_LEFTSHIFT,
        "alt" => KeyCode::KEY_LEFTALT,
        "super" | "meta" | "win" | "cmd" => KeyCode::KEY_LEFTMETA,
        _ => return format!("KEY_{}", n.to_uppercase()).parse().ok(),
    };
    Some(k)
}

impl Body for LinuxBody {
    fn monitors(&self) -> BodyResult<Vec<Monitor>> {
        list_monitors()
    }

    fn screenshots(&self, monitor: Option<&str>) -> BodyResult<Vec<Shot>> {
        let ms = list_monitors().unwrap_or_default();
        let bounds = self.current_bounds();
        let active_out = vyra_core::focus::read().map(|f| f.output);

        // 1) Araç çağrısında açıkça monitör verilmişse ona uy (`"all"`, `"auto"`, `"DP-2"`, `"sol"`...).
        if let Some(req) = monitor.map(str::trim).filter(|s| !s.is_empty()) {
            let low = req.to_lowercase();
            if low == "all" || low == "tümü" || low == "hepsi" {
                return self.capture_all(&ms);
            }
            if let Some(m) = resolve_monitor(&ms, req, active_out.as_deref()) {
                return Ok(vec![crate::shot::capture_screen(
                    bounds,
                    (m.x, m.y, m.width, m.height),
                    &m.name,
                )?]);
            }
            return Ok(vec![crate::shot::capture_region(bounds, None, None)?]);
        }

        // 2) Parametre boşsa: kullanıcının `vision_scope` ayarına bak (`all` varsayılan: tüm ekranlar).
        let s = vyra_core::settings::Settings::load();
        match s.vision_mode() {
            "active" => {
                if let Some(m) = resolve_monitor(&ms, "auto", active_out.as_deref()) {
                    return Ok(vec![crate::shot::capture_screen(
                        bounds,
                        (m.x, m.y, m.width, m.height),
                        &m.name,
                    )?]);
                }
            }
            "pill" => {
                if let Some(m) = resolve_monitor(&ms, s.monitor_mode(), active_out.as_deref()) {
                    return Ok(vec![crate::shot::capture_screen(
                        bounds,
                        (m.x, m.y, m.width, m.height),
                        &m.name,
                    )?]);
                }
            }
            _ => return self.capture_all(&ms),
        }
        self.capture_all(&ms)
    }

    fn screenshot_crop(&self, region: (i32, i32, i32, i32)) -> BodyResult<Shot> {
        crate::shot::capture_crop(self.current_bounds(), region)
    }

    fn snapshot(
        &self,
        app: Option<&str>,
        query: Option<&str>,
        max_nodes: usize,
    ) -> BodyResult<Vec<Node>> {
        let (nodes, centers) = zbus::block_on(crate::a11y::snapshot(app, query, max_nodes))
            .map_err(|e| {
                format!("{e} (uygulamalar erişilebilirliği açmamış olabilir: org.a11y.Status IsEnabled)")
            })?;
        *self.centers.lock_safe() = centers;
        Ok(nodes)
    }

    fn click(&self, target: Target, button: Button) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let btn_name = match button {
            Button::Left => "left",
            Button::Right => "right",
            Button::Double => "double",
        };
        let (x, y) = match target {
            Target::Xy(x, y) => (x, y),
            Target::Id(id) => {
                let r = self
                    .centers
                    .lock()
                    .unwrap()
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| format!("{id} numaralı öğe yok; önce snapshot al"))?;
                if let Some(wid) = &r.win_id {
                    let focused = vyra_core::focus::read().is_some_and(|f| f.id == *wid);
                    if !focused {
                        let _ = vyra_core::focus::activate_window(wid);
                        // Pencere gerçekten öne gelene kadar (en çok 240 ms) bekle: tıklama alttaki pencereye düşmesin.
                        for _ in 0..8 {
                            if vyra_core::focus::read().is_some_and(|f| f.id == *wid) {
                                break;
                            }
                            sleep(Duration::from_millis(30));
                        }
                    }
                }
                if r.action && !r.is_input && matches!(button, Button::Left) {
                    // Canlı imleç efekti açıksa AT-SPI tıklamasından önce imleci akıcı biçimde düğmenin üstüne kaydır.
                    if fx {
                        if let Some((cx, cy)) = r.center {
                            self.move_to(cx, cy)?;
                        }
                    }
                    if zbus::block_on(crate::a11y::do_action(&r.bus, &r.path)).unwrap_or(false) {
                        if fx {
                            if let Some((cx, cy)) = r.center {
                                vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                                    x: cx,
                                    y: cy,
                                    btn: btn_name.into(),
                                });
                            }
                        }
                        return Ok(());
                    }
                }
                r.center
                    .ok_or_else(|| format!("{id} numaralı öğenin konumu bilinmiyor"))?
            }
        };
        let prof = speed_profile();
        self.move_to(x, y)?;
        sleep(Duration::from_millis(prof.pre_click_ms));
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x,
                y,
                btn: btn_name.into(),
            });
        }
        match button {
            Button::Left => self.button(KeyCode::BTN_LEFT),
            Button::Right => self.button(KeyCode::BTN_RIGHT),
            Button::Double => {
                self.button(KeyCode::BTN_LEFT)?;
                sleep(Duration::from_millis(prof.double_gap_ms));
                self.button(KeyCode::BTN_LEFT)
            }
        }
    }

    fn hover(&self, target: Target) -> BodyResult<()> {
        let (x, y) = match target {
            Target::Xy(x, y) => (x, y),
            Target::Id(id) => {
                let r = self
                    .centers
                    .lock()
                    .unwrap()
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| format!("{id} numaralı öğe yok; önce snapshot al"))?;
                r.center
                    .ok_or_else(|| format!("{id} numaralı öğenin konumu bilinmiyor"))?
            }
        };
        self.move_to(x, y)?;
        sleep(Duration::from_millis(30));
        Ok(())
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let t0 = vyra_core::cursor_fx::mark_action_start();
        let prof = speed_profile();
        self.move_to(from.0, from.1)?;
        sleep(Duration::from_millis(prof.pre_click_ms));
        {
            let mut d = self.ptr.lock_safe();
            io(d.emit(&[*KeyEvent::new(KeyCode::BTN_LEFT, 1)]))?;
        }
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x: from.0,
                y: from.1,
                btn: "left".into(),
            });
        }
        sleep(Duration::from_millis(prof.pre_click_ms));
        let steps = if fx { 16 } else { 10 };
        // Düğme basılıyken hata olsa da mutlaka bırakılır (takılı sürükleme kalmasın).
        let moved = (|| -> BodyResult<bool> {
            let mut aborted = false;
            for (x, y) in crate::glide_points(from, to, steps) {
                if vyra_core::cursor_fx::yielded_since(t0) {
                    aborted = true;
                    break;
                }
                self.move_raw(x, y)?;
                if fx {
                    vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Drag { x, y });
                }
                sleep(Duration::from_millis(prof.drag_step_ms));
            }
            sleep(Duration::from_millis(prof.pre_click_ms));
            Ok(aborted)
        })();
        let up = {
            let mut d = self.ptr.lock_safe();
            io(d.emit(&[*KeyEvent::new(KeyCode::BTN_LEFT, 0)]))
        };
        let aborted = moved?;
        up?;
        if aborted {
            return Err("Kullanıcı fareye dokundu; sürükleme durduruldu.".into());
        }
        Ok(())
    }

    fn type_text(&self, text: &str) -> BodyResult<()> {
        // Düzen içinde olmayan karakter (emoji, özel sembol) varsa doğrudan pano ile yapıştır.
        let all_mappable = text
            .chars()
            .all(|c| matches!(c, '\n' | '\t') || self.lookup_char(c).is_some());
        if !all_mappable {
            return self.paste_chunk(text);
        }
        for ch in text.chars() {
            let (code, mods) = match ch {
                '\n' => (KeyCode::KEY_ENTER, vec![]),
                '\t' => (KeyCode::KEY_TAB, vec![]),
                c => self
                    .lookup_char(c)
                    .ok_or_else(|| format!("'{c}' karakteri mevcut klavye düzeninde yok"))?,
            };
            self.press(&[code], &mods)?;
        }
        Ok(())
    }

    fn key(&self, combo: &str) -> BodyResult<()> {
        let (mods, key) =
            parse_combo(combo).ok_or_else(|| format!("geçersiz tuş birleşimi: {combo}"))?;
        let mods: Vec<KeyCode> = mods
            .iter()
            .map(|m| named_key(m).ok_or_else(|| format!("bilinmeyen tuş: {m}")))
            .collect::<Result<_, _>>()?;
        let k = named_key(&key).ok_or_else(|| format!("bilinmeyen tuş: {key}"))?;
        self.press(&[k], &mods)
    }

    fn scroll(&self, dir: Dir, amount: u32) -> BodyResult<()> {
        let (axis, v) = match dir {
            Dir::Up => (RelativeAxisCode::REL_WHEEL, 1),
            Dir::Down => (RelativeAxisCode::REL_WHEEL, -1),
            Dir::Left => (RelativeAxisCode::REL_HWHEEL, -1),
            Dir::Right => (RelativeAxisCode::REL_HWHEEL, 1),
        };
        let mut d = self.wheel.lock_safe();
        for _ in 0..amount.min(50) {
            io(d.emit(&[*RelativeAxisEvent::new(axis, v)]))?;
            sleep(Duration::from_millis(15));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kscreen_sinir_kutusu_ve_monitorler() {
        let j = r#"{"outputs":[
            {"name":"DP-2","enabled":true,"priority":1,"pos":{"x":1080,"y":0},"size":{"width":1920,"height":1080},"scale":1.0},
            {"name":"DP-1","enabled":true,"priority":2,"pos":{"x":0,"y":0},"size":{"width":1080,"height":1920},"scale":1.0},
            {"name":"HDMI-1","enabled":false,"priority":3,"pos":{"x":9999,"y":0},"size":{"width":10,"height":10},"scale":1.0}]}"#;
        assert_eq!(bounds_from_kscreen(j).unwrap(), (0, 0, 3000, 1920));
        let ms = monitors_from_kscreen(j).unwrap();
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0].name, "DP-2");
        assert!(ms[0].primary);
        assert_eq!(
            resolve_monitor(&ms, "DP-1", None).map(|m| m.name.as_str()),
            Some("DP-1")
        );
        assert_eq!(
            resolve_monitor(&ms, "sol", None).map(|m| m.name.as_str()),
            Some("DP-1")
        );
        assert_eq!(
            resolve_monitor(&ms, "sağ", None).map(|m| m.name.as_str()),
            Some("DP-2")
        );
        assert_eq!(
            resolve_monitor(&ms, "auto", Some("DP-1")).map(|m| m.name.as_str()),
            Some("DP-1")
        );
        assert_eq!(resolve_monitor(&ms, "all", Some("DP-1")), None);
    }

    #[test]
    fn kscreen_olcek_mantiksal_boyutu_verir() {
        let j = r#"{"outputs":[{"name":"eDP-1","enabled":true,"priority":1,"pos":{"x":0,"y":0},"size":{"width":3840,"height":2160},"scale":2.0}]}"#;
        assert_eq!(bounds_from_kscreen(j).unwrap(), (0, 0, 1920, 1080));
    }

    #[test]
    fn hyprland_sway_xrandr_monitor_ayristirma() {
        let hypr = r#"[{"name":"DP-1","x":0,"y":0,"width":1920,"height":1080,"scale":1.0,"transform":1,"focused":false},{"name":"DP-2","x":1080,"y":0,"width":1920,"height":1080,"scale":1.0,"transform":0,"focused":true}]"#;
        let hm = monitors_from_hyprctl(hypr).unwrap();
        assert_eq!(hm.len(), 2);
        assert_eq!((hm[0].width, hm[0].height), (1080, 1920));
        assert!(hm[1].primary);

        let sway = r#"[{"name":"eDP-1","active":true,"focused":true,"rect":{"x":0,"y":0,"width":1920,"height":1080}},{"name":"HDMI-1","active":false,"rect":{"x":0,"y":0,"width":0,"height":0}}]"#;
        let sm = monitors_from_sway(sway).unwrap();
        assert_eq!(sm.len(), 1);
        assert_eq!(sm[0].name, "eDP-1");

        let xr = "Screen 0: minimum 320 x 200\nDP-2 connected primary 1920x1080+1080+0 (normal)\nDP-1 connected 1080x1920+0+0 left (normal)\nHDMI-1 disconnected\n";
        let xm = monitors_from_xrandr(xr).unwrap();
        assert_eq!(xm.len(), 2);
        assert!(xm[0].primary && xm[0].x == 1080);
        assert_eq!((xm[1].width, xm[1].height), (1080, 1920));
    }

    #[test]
    fn tus_adlari() {
        assert_eq!(named_key("Enter"), Some(KeyCode::KEY_ENTER));
        assert_eq!(named_key("a"), Some(KeyCode::KEY_A));
        assert_eq!(named_key("f5"), Some(KeyCode::KEY_F5));
        assert_eq!(named_key("yokboyletus"), None);
    }

    #[test]
    fn yarida_kalan_basista_tuslar_ters_sirayla_birakilir() {
        let held = [
            KeyCode::KEY_LEFTCTRL,
            KeyCode::KEY_LEFTSHIFT,
            KeyCode::KEY_T,
        ];
        assert_eq!(
            release_order(&held),
            vec![
                KeyCode::KEY_T,
                KeyCode::KEY_LEFTSHIFT,
                KeyCode::KEY_LEFTCTRL
            ]
        );
        assert!(release_order(&[]).is_empty());
    }
}
