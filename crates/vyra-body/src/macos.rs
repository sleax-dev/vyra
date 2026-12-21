//! macOS yerel beden: fare/kaydırma için doğrudan CoreGraphics FFI (<1 ms, süreç açmaz);
//! `screencapture` + ortak cetvelli kodlayıcı (`shot.rs`) ve `System Events` erişilebilirlik ağacı.
//! Dış bağımlılık veya ek izin aracı gerektirmez (yalnız macOS Erişilebilirlik + Ekran Kaydı izinleri).
use crate::shot::{self, Region, MAX, MULTI_MAX};
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vyra_core::body::{parse_combo, Body, BodyResult, Button, Dir, Monitor, Node, Shot, Target};
use vyra_core::LockExt;

/// Doğrudan macOS CoreGraphics + CoreFoundation FFI: `click`/`hover`/`drag`/`scroll` sıcak yolunda
/// `osascript` süreci açmadan <1 ms tepki verir.
mod cg {
    use std::ffi::c_void;

    pub const K_CG_HID_EVENT_TAP: u32 = 0;
    pub const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    pub const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    pub const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
    pub const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
    pub const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
    pub const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
    pub const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    pub const K_CG_MOUSE_BUTTON_RIGHT: u32 = 1;
    pub const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
    pub const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;
    pub const K_CG_SCROLL_EVENT_UNIT_LINE: u32 = 1;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
        fn CGEventCreateMouseEvent(
            source: *const c_void,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> *mut c_void;
        fn CGEventCreateScrollWheelEvent(
            source: *const c_void,
            units: u32,
            wheel_count: u32,
            wheel1: i32,
            ...
        ) -> *mut c_void;
        fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        unsafe {
            let ev = CGEventCreate(std::ptr::null());
            if ev.is_null() {
                return None;
            }
            let pt = CGEventGetLocation(ev);
            CFRelease(ev.cast());
            Some((pt.x.round() as i32, pt.y.round() as i32))
        }
    }

    pub fn post_mouse(ev_type: u32, x: i32, y: i32, btn: u32, click_state: Option<i64>) {
        let pt = CGPoint {
            x: f64::from(x),
            y: f64::from(y),
        };
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG as i64;
        unsafe {
            let ev = CGEventCreateMouseEvent(std::ptr::null(), ev_type, pt, btn);
            if ev.is_null() {
                return;
            }
            if let Some(c) = click_state {
                CGEventSetIntegerValueField(ev, K_CG_MOUSE_EVENT_CLICK_STATE, c);
            }
            CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, tag);
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev.cast());
        }
    }

    pub fn post_scroll(dy: i32, dx: i32) {
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG as i64;
        unsafe {
            let ev = CGEventCreateScrollWheelEvent(
                std::ptr::null(),
                K_CG_SCROLL_EVENT_UNIT_LINE,
                2,
                dy,
                dx,
            );
            if ev.is_null() {
                return;
            }
            CGEventSetIntegerValueField(ev, K_CG_EVENT_SOURCE_USER_DATA, tag);
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev.cast());
        }
    }
}

pub struct MacBody {
    /// Son `snapshot` öğelerinin ekran merkezleri (`id -> (cx, cy)`).
    nodes: Mutex<HashMap<u32, (i32, i32)>>,
    /// Son imleç konumu (akıcı kübik ease-out süzülme için).
    last_pos: Mutex<Option<(i32, i32)>>,
    monitors_cache: Mutex<Option<(Instant, Vec<Monitor>)>>,
}

impl MacBody {
    pub fn new() -> BodyResult<Self> {
        Ok(Self {
            nodes: Mutex::new(HashMap::new()),
            last_pos: Mutex::new(None),
            monitors_cache: Mutex::new(None),
        })
    }

    fn current_start(&self, target: (i32, i32)) -> (i32, i32) {
        if let Some(pos) = *self.last_pos.lock_safe() {
            return pos;
        }
        if let Some(pos) = cg::get_cursor_pos() {
            return pos;
        }
        ((target.0 - 120).max(16), (target.1 - 70).max(16))
    }

    /// Doğrudan CoreGraphics ile akıcı kübik süzülme; her adımda fiziksel kullanıcı dokunuşunu kontrol eder.
    fn glide_native(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        fx: bool,
        drag: bool,
        t0: Option<u64>,
    ) -> BodyResult<()> {
        let move_ev = if drag {
            cg::K_CG_EVENT_LEFT_MOUSE_DRAGGED
        } else {
            cg::K_CG_EVENT_MOUSE_MOVED
        };
        if !fx && !drag {
            cg::post_mouse(move_ev, to.0, to.1, cg::K_CG_MOUSE_BUTTON_LEFT, None);
            *self.last_pos.lock_safe() = Some(to);
            return Ok(());
        }
        let mode = vyra_core::settings::Settings::load();
        let (pts, step_ms) = crate::plan_glide(from, to, mode.speed_mode());
        let step_ms = if drag { step_ms.max(8) } else { step_ms };
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Start {
                x: from.0,
                y: from.1,
            });
        }
        for (x, y) in pts {
            if let Some(stamp) = t0 {
                if fx && vyra_core::cursor_fx::yielded_since(stamp) {
                    return Err("Kullanıcı fareye dokundu; işlem durduruldu.".into());
                }
            }
            cg::post_mouse(move_ev, x, y, cg::K_CG_MOUSE_BUTTON_LEFT, None);
            *self.last_pos.lock_safe() = Some((x, y));
            if fx {
                let ev = if drag {
                    vyra_core::cursor_fx::FxEvent::Drag { x, y }
                } else {
                    vyra_core::cursor_fx::FxEvent::Move { x, y }
                };
                vyra_core::cursor_fx::emit(&ev);
            }
            if step_ms > 0 {
                std::thread::sleep(Duration::from_millis(step_ms));
            }
        }
        cg::post_mouse(move_ev, to.0, to.1, cg::K_CG_MOUSE_BUTTON_LEFT, None);
        *self.last_pos.lock_safe() = Some(to);
        Ok(())
    }

    fn resolve_target(&self, target: Target) -> BodyResult<(i32, i32)> {
        match target {
            Target::Xy(x, y) => Ok((x, y)),
            Target::Id(id) => self
                .nodes
                .lock()
                .unwrap()
                .get(&id)
                .copied()
                .ok_or_else(|| format!("öğe #{id} bulunamadı (önce snapshot al)")),
        }
    }

    fn capture_all(&self) -> BodyResult<(image::DynamicImage, Region, Vec<Monitor>)> {
        let ms = self.monitors()?;
        let ws = bounds_of(&ms);
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("mac.png");
        let st = Command::new("screencapture")
            .args(["-x", "-C"])
            .arg(&file)
            .status()
            .map_err(|e| format!("screencapture çalıştırılamadı: {e}"))?;
        if !st.success() || !file.exists() {
            return Err("ekran görüntüsü alınamadı (Sistem Ayarları → Gizlilik → Ekran Kaydı iznini kontrol et)".into());
        }
        let img = image::open(&file).map_err(|e| e.to_string())?;
        Ok((img, ws, ms))
    }
}

fn jxa(script: &str) -> BodyResult<String> {
    let out = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output()
        .map_err(|e| format!("osascript çalıştırılamadı: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "osascript başarısız".into()
        } else {
            err
        })
    }
}

fn bounds_of(ms: &[Monitor]) -> Region {
    if ms.is_empty() {
        return (0, 0, 1920, 1080);
    }
    let x0 = ms.iter().map(|m| m.x).min().unwrap_or(0);
    let y0 = ms.iter().map(|m| m.y).min().unwrap_or(0);
    let x1 = ms.iter().map(|m| m.x + m.width).max().unwrap_or(1920);
    let y1 = ms.iter().map(|m| m.y + m.height).max().unwrap_or(1080);
    (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
}

impl Body for MacBody {
    fn monitors(&self) -> BodyResult<Vec<Monitor>> {
        {
            let guard = self.monitors_cache.lock_safe();
            if let Some((t, ref ms)) = *guard {
                if t.elapsed() < Duration::from_secs(3) && !ms.is_empty() {
                    return Ok(ms.clone());
                }
            }
        }
        let js = r#"
ObjC.import('AppKit');
const screens = $.NSScreen.screens;
const n = screens.count;
const mainH = n > 0 ? screens.objectAtIndex(0).frame.size.height : 1080;
const out = [];
for (let i = 0; i < n; i++) {
  const s = screens.objectAtIndex(i);
  const f = s.frame;
  const name = s.localizedName ? ObjC.unwrap(s.localizedName) : ('Display-' + (i + 1));
  out.push({
    name: String(name),
    x: Math.round(f.origin.x),
    y: Math.round(mainH - f.origin.y - f.size.height),
    width: Math.round(f.size.width),
    height: Math.round(f.size.height),
    primary: i === 0
  });
}
JSON.stringify(out);
"#;
        let raw = jxa(js)?;
        let parsed: Vec<Monitor> = serde_json::from_str(&raw)
            .map_err(|e| format!("monitör listesi ayrıştırılamadı: {e}"))?;
        if !parsed.is_empty() {
            *self.monitors_cache.lock_safe() = Some((Instant::now(), parsed.clone()));
        }
        Ok(parsed)
    }

    fn screenshots(&self, monitor: Option<&str>) -> BodyResult<Vec<Shot>> {
        let (img, ws, ms) = self.capture_all()?;
        if let Some(q) = monitor
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            let found = if q.eq_ignore_ascii_case("primary") || q.eq_ignore_ascii_case("ana") {
                ms.iter().find(|m| m.primary)
            } else {
                ms.iter().find(|m| m.name.eq_ignore_ascii_case(q))
            }
            .or_else(|| ms.first());
            if let Some(m) = found {
                return Ok(vec![shot::encode_region(
                    &img,
                    ws,
                    Some((m.x, m.y, m.width, m.height)),
                    Some(m.name.clone()),
                    MAX,
                )?]);
            }
        }
        if ms.len() <= 3 && !ms.is_empty() {
            let lim = if ms.len() == 1 { MAX } else { MULTI_MAX };
            ms.iter()
                .map(|m| {
                    shot::encode_region(
                        &img,
                        ws,
                        Some((m.x, m.y, m.width, m.height)),
                        Some(m.name.clone()),
                        lim,
                    )
                })
                .collect()
        } else {
            Ok(vec![shot::encode_region(&img, ws, None, None, MAX)?])
        }
    }

    fn screenshot_crop(&self, region: (i32, i32, i32, i32)) -> BodyResult<Shot> {
        let (img, ws, _) = self.capture_all()?;
        shot::encode_region_with_step(&img, ws, Some(region), Some("zoom".into()), MAX, 100, 50)
    }

    fn snapshot(
        &self,
        app: Option<&str>,
        query: Option<&str>,
        max_nodes: usize,
    ) -> BodyResult<Vec<Node>> {
        let app_js = serde_json::to_string(app.unwrap_or("")).map_err(|e| e.to_string())?;
        let q_js = serde_json::to_string(query.unwrap_or("")).map_err(|e| e.to_string())?;
        let lim = max_nodes.clamp(10, 200);
        let js = format!(
            r#"
const se = Application('System Events');
const want = {app_js}.toLowerCase();
const q = {q_js}.toLowerCase();
let proc = null;
if (want) {{
  const ps = se.applicationProcesses.whose({{backgroundOnly: false}})();
  proc = ps.find(p => p.name().toLowerCase().includes(want));
}}
if (!proc) proc = se.applicationProcesses.whose({{frontmost: true}})()[0];
const out = [];
if (proc && proc.windows.length > 0) {{
  const els = proc.windows[0].entireContents();
  for (let i = 0; i < els.length && out.length < {lim}; i++) {{
    try {{
      const e = els[i];
      const role = String(e.role() || '').replace(/^AX/, '');
      const name = String(e.title() || e.description() || e.name() || '').trim();
      if (!name) continue;
      if (q && !name.toLowerCase().includes(q) && !role.toLowerCase().includes(q)) continue;
      const pos = e.position();
      const sz = e.size();
      if (!pos || !sz || sz[0] < 4 || sz[1] < 4) continue;
      out.push({{role, name: name.slice(0, 80), x: Math.round(pos[0]), y: Math.round(pos[1]), w: Math.round(sz[0]), h: Math.round(sz[1])}});
    }} catch (_) {{}}
  }}
}}
JSON.stringify(out);
"#
        );
        let raw = jxa(&js)?;
        let items: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
        let mut cache = self.nodes.lock_safe();
        cache.clear();
        let mut nodes = Vec::new();
        for (i, v) in items.into_iter().enumerate() {
            let id = (i + 1) as u32;
            let x = v["x"].as_i64().unwrap_or(0) as i32;
            let y = v["y"].as_i64().unwrap_or(0) as i32;
            let w = v["w"].as_i64().unwrap_or(0) as i32;
            let h = v["h"].as_i64().unwrap_or(0) as i32;
            cache.insert(id, (x + w / 2, y + h / 2));
            nodes.push(Node {
                id,
                role: v["role"].as_str().unwrap_or("element").to_string(),
                name: v["name"].as_str().unwrap_or("").to_string(),
                rect: Some((x, y, w, h)),
                text: None,
            });
        }
        Ok(nodes)
    }

    fn click(&self, target: Target, button: Button) -> BodyResult<()> {
        let (x, y) = self.resolve_target(target)?;
        let fx = vyra_core::cursor_fx::enabled();
        let t0 = vyra_core::cursor_fx::mark_action_start();
        let start = self.current_start((x, y));
        let btn_name = match button {
            Button::Left => "left",
            Button::Right => "right",
            Button::Double => "double",
        };
        let (down, up, btn, clicks) = match button {
            Button::Left => (
                cg::K_CG_EVENT_LEFT_MOUSE_DOWN,
                cg::K_CG_EVENT_LEFT_MOUSE_UP,
                cg::K_CG_MOUSE_BUTTON_LEFT,
                1i64,
            ),
            Button::Right => (
                cg::K_CG_EVENT_RIGHT_MOUSE_DOWN,
                cg::K_CG_EVENT_RIGHT_MOUSE_UP,
                cg::K_CG_MOUSE_BUTTON_RIGHT,
                1i64,
            ),
            Button::Double => (
                cg::K_CG_EVENT_LEFT_MOUSE_DOWN,
                cg::K_CG_EVENT_LEFT_MOUSE_UP,
                cg::K_CG_MOUSE_BUTTON_LEFT,
                2i64,
            ),
        };
        self.glide_native(start, (x, y), fx, false, Some(t0))?;
        if fx && vyra_core::cursor_fx::yielded_since(t0) {
            return Err("Kullanıcı fareye dokundu; işlem durduruldu.".into());
        }
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x,
                y,
                btn: btn_name.into(),
            });
        }
        for c in 1..=clicks {
            cg::post_mouse(down, x, y, btn, Some(c));
            std::thread::sleep(Duration::from_millis(12));
            cg::post_mouse(up, x, y, btn, Some(c));
            if c < clicks {
                std::thread::sleep(Duration::from_millis(35));
            }
        }
        Ok(())
    }

    fn hover(&self, target: Target) -> BodyResult<()> {
        let (x, y) = self.resolve_target(target)?;
        let fx = vyra_core::cursor_fx::enabled();
        let t0 = vyra_core::cursor_fx::mark_action_start();
        let start = self.current_start((x, y));
        self.glide_native(start, (x, y), fx, false, Some(t0))
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let t0 = vyra_core::cursor_fx::mark_action_start();
        cg::post_mouse(
            cg::K_CG_EVENT_MOUSE_MOVED,
            from.0,
            from.1,
            cg::K_CG_MOUSE_BUTTON_LEFT,
            None,
        );
        *self.last_pos.lock_safe() = Some(from);
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x: from.0,
                y: from.1,
                btn: "left".into(),
            });
        }
        cg::post_mouse(
            cg::K_CG_EVENT_LEFT_MOUSE_DOWN,
            from.0,
            from.1,
            cg::K_CG_MOUSE_BUTTON_LEFT,
            Some(1),
        );
        std::thread::sleep(Duration::from_millis(16));
        let res = self.glide_native(from, to, fx, true, Some(t0));
        cg::post_mouse(
            cg::K_CG_EVENT_LEFT_MOUSE_UP,
            to.0,
            to.1,
            cg::K_CG_MOUSE_BUTTON_LEFT,
            Some(1),
        );
        res
    }

    fn type_text(&self, text: &str) -> BodyResult<()> {
        // Unicode (Türkçe, CJK, Arapça, Kiril dahil) %100 doğru: pbcopy + Cmd+V.
        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("pbcopy çalıştırılamadı: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        let _ = child.wait();
        self.key("cmd+v")
    }

    fn key(&self, combo: &str) -> BodyResult<()> {
        let (mods, key) = parse_combo(combo).ok_or_else(|| format!("geçersiz tuş: {combo}"))?;
        let mut using = Vec::new();
        for m in &mods {
            match m.as_str() {
                // macOS'ta ortak kısayollar (ctrl+l, ctrl+t, ctrl+k, ctrl+v) varsayılan olarak Command'a eşlenir,
                // ancak ctrl+Tab (sekme değiştirme) gerçek Control tuşudur!
                "cmd" | "super" | "meta" | "win" => using.push("command down"),
                "ctrl" | "control" => {
                    if key == "tab" {
                        using.push("control down");
                    } else {
                        using.push("command down");
                    }
                }
                "shift" => using.push("shift down"),
                "alt" | "option" => using.push("option down"),
                _ => {}
            }
        }
        let mods_js = serde_json::to_string(&using).map_err(|e| e.to_string())?;
        let code: Option<i32> = match key.as_str() {
            "enter" | "return" => Some(36),
            "tab" => Some(48),
            "space" => Some(49),
            "backspace" => Some(51),
            "escape" | "esc" => Some(53),
            "delete" | "del" => Some(117),
            "left" => Some(123),
            "right" => Some(124),
            "down" => Some(125),
            "up" => Some(126),
            "home" => Some(115),
            "end" => Some(119),
            "pageup" => Some(116),
            "pagedown" => Some(121),
            _ => None,
        };
        let js = if let Some(kc) = code {
            format!("Application('System Events').keyCode({kc}, {{using: {mods_js}}});")
        } else {
            let ks = serde_json::to_string(&key).map_err(|e| e.to_string())?;
            format!("Application('System Events').keystroke({ks}, {{using: {mods_js}}});")
        };
        jxa(&js).map(|_| ())
    }

    fn scroll(&self, dir: Dir, amount: u32) -> BodyResult<()> {
        let n = amount.clamp(1, 20) as i32;
        let (dy, dx) = match dir {
            Dir::Up => (n * 3, 0),
            Dir::Down => (-n * 3, 0),
            Dir::Left => (0, n * 3),
            Dir::Right => (0, -n * 3),
        };
        cg::post_scroll(dy, dx);
        Ok(())
    }
}

/// macOS fiziksel fare dokunuş izleyici: `CGEventTap` (yalnız dinleme, kilitlemez) üzerinden
/// `kCGEventSourceUserData != VIRTUAL_TAG` olan gerçek kullanıcı fare hareket/tıklamasını yakalar.
pub fn watch_user_mouse(on_touch: impl Fn() + Send + Sync + 'static) {
    let tag = vyra_core::cursor_fx::VIRTUAL_TAG;
    let swift = format!(
        r#"
import CoreGraphics
import Foundation
let tag: Int64 = {tag}
var acc: Double = 0
var lastWin = Date()
var lastFire = Date.distantPast
let mask = (1 << CGEventType.mouseMoved.rawValue) | (1 << CGEventType.leftMouseDown.rawValue) | (1 << CGEventType.rightMouseDown.rawValue)
if let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly, eventsOfInterest: CGEventMask(mask), callback: {{ _, type, event, _ in
    if event.getIntegerValueField(.eventSourceUserData) == tag {{ return Unmanaged.passUnretained(event) }}
    let now = Date()
    if now.timeIntervalSince(lastWin) > 0.32 {{ acc = 0; lastWin = now }}
    var hit = (type == .leftMouseDown || type == .rightMouseDown)
    if type == .mouseMoved {{
        acc += abs(event.getDoubleValueField(.mouseEventDeltaX)) + abs(event.getDoubleValueField(.mouseEventDeltaY))
        if acc >= 28 {{ hit = true }}
    }}
    if hit && now.timeIntervalSince(lastFire) > 0.35 {{
        acc = 0; lastFire = now
        print("TOUCH"); fflush(stdout)
    }}
    return Unmanaged.passUnretained(event)
}}, userInfo: nil) {{
    let src = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
    CFRunLoopAddSource(CFRunLoopGetCurrent(), src, .commonModes)
    CGEvent.tapEnable(tap: tap, enable: true)
    CFRunLoopRun()
}}
"#
    );
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        let Ok(mut child) = Command::new("swift")
            .args(["-e", &swift])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let Some(out) = child.stdout.take() else {
            return;
        };
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if line.trim() == "TOUCH" {
                on_touch();
            }
        }
    });
}
