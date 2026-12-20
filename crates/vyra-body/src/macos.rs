//! macOS yerel beden: CoreGraphics/AppKit (JXA `osascript -l JavaScript`), `screencapture` + ortak cetvelli
//! kodlayıcı (`shot.rs`) ve `System Events` erişilebilirlik ağacı. Dış bağımlılık veya ek izin aracı gerektirmez
//! (yalnız macOS Erişilebilirlik + Ekran Kaydı izinleri).
use crate::shot::{self, Region, MAX, MULTI_MAX};
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use vyra_core::body::{parse_combo, Body, BodyResult, Button, Dir, Monitor, Node, Shot, Target};
use vyra_core::LockExt;

pub struct MacBody {
    /// Son `snapshot` öğelerinin ekran merkezleri (`id -> (cx, cy)`).
    nodes: Mutex<HashMap<u32, (i32, i32)>>,
    /// Son imleç konumu (akıcı kübik ease-out süzülme için).
    last_pos: Mutex<Option<(i32, i32)>>,
}

impl MacBody {
    pub fn new() -> BodyResult<Self> {
        Ok(Self {
            nodes: Mutex::new(HashMap::new()),
            last_pos: Mutex::new(None),
        })
    }

    fn glide_params() -> (usize, u64) {
        match vyra_core::settings::Settings::load().speed_mode() {
            "deliberate" => (32, 8),
            "balanced" => (22, 7),
            _ => (15, 6),
        }
    }

    fn emit_fx_glide(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        _steps: usize,
        _step_ms: u64,
        drag: bool,
    ) {
        let mode = vyra_core::settings::Settings::load();
        let (pts, step_ms) = crate::plan_glide(from, to, mode.speed_mode());
        std::thread::spawn(move || {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Start {
                x: from.0,
                y: from.1,
            });
            for (x, y) in pts {
                let ev = if drag {
                    vyra_core::cursor_fx::FxEvent::Drag { x, y }
                } else {
                    vyra_core::cursor_fx::FxEvent::Move { x, y }
                };
                vyra_core::cursor_fx::emit(&ev);
                if step_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(step_ms));
                }
            }
        });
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
        serde_json::from_str(&raw).map_err(|e| format!("monitör listesi ayrıştırılamadı: {e}"))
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
        let prev = *self.last_pos.lock_safe();
        let start = prev.unwrap_or(((x - 120).max(16), (y - 70).max(16)));
        let (steps, step_ms) = if fx { Self::glide_params() } else { (1, 0) };
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG;
        let btn_name = match button {
            Button::Left => "left",
            Button::Right => "right",
            Button::Double => "double",
        };
        let (down, up, btn, clicks) = match button {
            Button::Left => (1, 2, 0, 1),  // kCGEventLeftMouseDown/Up
            Button::Right => (3, 4, 1, 1), // kCGEventRightMouseDown/Up
            Button::Double => (1, 2, 0, 2),
        };
        if fx && steps > 1 {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Move {
                x: start.0,
                y: start.1,
            });
            self.emit_fx_glide(start, (x, y), steps, step_ms, false);
        }
        let delay_s = (step_ms as f64) / 1000.0;
        let js = format!(
            r#"
ObjC.import('CoreGraphics');
const tag = {tag};
function post(ev) {{ $.CGEventSetIntegerValueField(ev, $.kCGEventSourceUserData, tag); $.CGEventPost($.kCGHIDEventTap, ev); }}
const sx = {}, sy = {}, tx = {x}, ty = {y}, steps = {steps};
if (steps > 1) {{
  for (let i = 1; i <= steps; i++) {{
    const t = i / steps, e = 1 - Math.pow(1 - t, 3);
    post($.CGEventCreateMouseEvent(null, 5, $.CGPointMake(Math.round(sx + (tx - sx) * e), Math.round(sy + (ty - sy) * e)), 0));
    delay({delay_s});
  }}
}} else {{
  post($.CGEventCreateMouseEvent(null, 5, $.CGPointMake(tx, ty), 0));
}}
"#,
            start.0, start.1
        );
        jxa(&js)?;
        *self.last_pos.lock_safe() = Some((x, y));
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
        let click_js = format!(
            r#"
ObjC.import('CoreGraphics');
const tag = {tag};
const pt = $.CGPointMake({x}, {y});
for (let c = 1; c <= {clicks}; c++) {{
  const d = $.CGEventCreateMouseEvent(null, {down}, pt, {btn});
  const u = $.CGEventCreateMouseEvent(null, {up}, pt, {btn});
  $.CGEventSetIntegerValueField(d, $.kCGMouseEventClickState, c);
  $.CGEventSetIntegerValueField(u, $.kCGMouseEventClickState, c);
  $.CGEventSetIntegerValueField(d, $.kCGEventSourceUserData, tag);
  $.CGEventSetIntegerValueField(u, $.kCGEventSourceUserData, tag);
  $.CGEventPost($.kCGHIDEventTap, d);
  $.CGEventPost($.kCGHIDEventTap, u);
}}
"#
        );
        jxa(&click_js).map(|_| ())
    }

    fn hover(&self, target: Target) -> BodyResult<()> {
        let (x, y) = self.resolve_target(target)?;
        let fx = vyra_core::cursor_fx::enabled();
        let prev = *self.last_pos.lock_safe();
        let start = prev.unwrap_or(((x - 120).max(16), (y - 70).max(16)));
        let (steps, step_ms) = if fx { Self::glide_params() } else { (1, 0) };
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG;
        if fx && steps > 1 {
            self.emit_fx_glide(start, (x, y), steps, step_ms, false);
        }
        let delay_s = (step_ms as f64) / 1000.0;
        let js = format!(
            r#"
ObjC.import('CoreGraphics');
const tag = {tag};
function post(ev) {{ $.CGEventSetIntegerValueField(ev, $.kCGEventSourceUserData, tag); $.CGEventPost($.kCGHIDEventTap, ev); }}
for (let i = 1; i <= {steps}; i++) {{
  const t = i / {steps}, e = 1 - Math.pow(1 - t, 3);
  post($.CGEventCreateMouseEvent(null, 5, $.CGPointMake(Math.round({} + ({x} - {}) * e), Math.round({} + ({y} - {}) * e)), 0));
  if ({steps} > 1) delay({delay_s});
}}
"#,
            start.0, start.0, start.1, start.1
        );
        let r = jxa(&js).map(|_| ());
        *self.last_pos.lock_safe() = Some((x, y));
        r
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG;
        let steps = if fx { 16 } else { 8 };
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x: from.0,
                y: from.1,
                btn: "left".into(),
            });
            self.emit_fx_glide(from, to, steps, 14, true);
        }
        let js = format!(
            r#"
ObjC.import('CoreGraphics');
const tag = {tag};
function post(ev) {{ $.CGEventSetIntegerValueField(ev, $.kCGEventSourceUserData, tag); $.CGEventPost($.kCGHIDEventTap, ev); }}
const p0 = $.CGPointMake({}, {});
const p1 = $.CGPointMake({}, {});
post($.CGEventCreateMouseEvent(null, 1, p0, 0));
for (let i = 1; i <= {steps}; i++) {{
  const t = i / {steps}, e = 1 - Math.pow(1 - t, 3);
  const p = $.CGPointMake(Math.round(p0.x + (p1.x - p0.x) * e), Math.round(p0.y + (p1.y - p0.y) * e));
  post($.CGEventCreateMouseEvent(null, 6, p, 0));
  delay(0.014);
}}
post($.CGEventCreateMouseEvent(null, 2, p1, 0));
"#,
            from.0, from.1, to.0, to.1
        );
        let r = jxa(&js).map(|_| ());
        *self.last_pos.lock_safe() = Some(to);
        r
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
        let js = format!(
            "ObjC.import('CoreGraphics'); const ev = $.CGEventCreateScrollWheelEvent(null, 0, 2, {dy}, {dx}); $.CGEventPost($.kCGHIDEventTap, ev);"
        );
        jxa(&js).map(|_| ())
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
