//! Windows yerel beden: fare/kaydırma/monitör için doğrudan Win32 `user32.dll` FFI (<1 ms, süreç açmaz);
//! ekran görüntüsü, UIAutomation erişilebilirlik ağacı ve Unicode pano yazımı için PowerShell + .NET.
use crate::shot::{self, Region, MAX, MULTI_MAX};
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vyra_core::body::{parse_combo, Body, BodyResult, Button, Dir, Monitor, Node, Shot, Target};
use vyra_core::LockExt;

/// Doğrudan Win32 `user32.dll` FFI: `click`/`hover`/`drag`/`scroll`/`monitors` sıcak yolunda
/// PowerShell süreci açmadan <1 ms tepki verir.
mod win32 {
    use std::ffi::c_void;
    use vyra_core::body::Monitor;

    pub const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    pub const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    pub const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    pub const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;
    pub const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
    const MONITORINFOF_PRIMARY: u32 = 1;

    #[repr(C)]
    #[derive(Default, Copy, Clone)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Copy, Clone)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfoExW {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
        sz_device: [u16; 32],
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn mouse_event(dw_flags: u32, dx: i32, dy: i32, dw_data: i32, dw_extra_info: usize);
        fn EnumDisplayMonitors(
            hdc: *mut c_void,
            lprc_clip: *const Rect,
            lpfn_enum: extern "system" fn(isize, isize, *mut Rect, isize) -> i32,
            dw_data: isize,
        ) -> i32;
        fn GetMonitorInfoW(h_monitor: isize, lpmi: *mut MonitorInfoExW) -> i32;
    }

    /// Per-Monitor V2 DPI farkındalığı: %125/%150/%200 ölçekli Windows 11 monitörlerinde
    /// `SetCursorPos`, `EnumDisplayMonitors` ve ekran görüntüsü koordinatlarını birebir hizalar.
    pub fn enable_per_monitor_dpi() {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
        unsafe {
            let _ = SetProcessDpiAwarenessContext(-4isize);
        }
    }

    pub fn set_cursor_pos(x: i32, y: i32) {
        unsafe {
            SetCursorPos(x, y);
        }
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        let mut pt = Point::default();
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    pub fn mouse_btn(flags: u32, data: i32) {
        let tag = vyra_core::cursor_fx::VIRTUAL_TAG as usize;
        unsafe {
            mouse_event(flags, 0, 0, data, tag);
        }
    }

    extern "system" fn enum_proc(hmon: isize, _hdc: isize, _rect: *mut Rect, lparam: isize) -> i32 {
        let out = unsafe { &mut *(lparam as *mut Vec<Monitor>) };
        let mut info = MonitorInfoExW {
            cb_size: std::mem::size_of::<MonitorInfoExW>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            dw_flags: 0,
            sz_device: [0; 32],
        };
        if unsafe { GetMonitorInfoW(hmon, &mut info) } != 0 {
            let len = info
                .sz_device
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.sz_device.len());
            let raw = String::from_utf16_lossy(&info.sz_device[..len]);
            let name = raw.trim_start_matches("\\\\.\\").trim().to_string();
            let name = if name.is_empty() {
                format!("DISPLAY{}", out.len() + 1)
            } else {
                name
            };
            let r = info.rc_monitor;
            out.push(Monitor {
                name,
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
                primary: (info.dw_flags & MONITORINFOF_PRIMARY) != 0,
            });
        }
        1
    }

    pub fn enum_monitors() -> Vec<Monitor> {
        let mut out = Vec::new();
        let ptr = (&mut out as *mut Vec<Monitor>) as isize;
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), enum_proc, ptr);
        }
        out
    }
}

pub struct WindowsBody {
    nodes: Mutex<HashMap<u32, (i32, i32)>>,
    last_pos: Mutex<Option<(i32, i32)>>,
    monitors_cache: Mutex<Option<(Instant, Vec<Monitor>)>>,
}

impl WindowsBody {
    pub fn new() -> BodyResult<Self> {
        win32::enable_per_monitor_dpi();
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
        if let Some(pos) = win32::get_cursor_pos() {
            return pos;
        }
        ((target.0 - 120).max(16), (target.1 - 70).max(16))
    }

    /// Doğrudan Win32 `SetCursorPos` ile akıcı kübik süzülme; her adımda fiziksel kullanıcı dokunuşunu kontrol eder.
    fn glide_native(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        fx: bool,
        drag: bool,
        t0: Option<u64>,
    ) -> BodyResult<()> {
        if !fx && !drag {
            win32::set_cursor_pos(to.0, to.1);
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
            win32::set_cursor_pos(x, y);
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
        win32::set_cursor_pos(to.0, to.1);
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
        let file = dir.path().join("win.png");
        let path_ps = file.display().to_string().replace('\'', "''");
        let script = format!(
            r#"
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VyraDpi {{ [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); }}' -ErrorAction SilentlyContinue
try {{ [void][VyraDpi]::SetProcessDpiAwarenessContext([IntPtr](-4)) }} catch {{}}
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bmp = New-Object System.Drawing.Bitmap $vs.Width, $vs.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($vs.Left, $vs.Top, 0, 0, $bmp.Size)
$bmp.Save('{path_ps}', [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
"#
        );
        ps(&script)?;
        let img = image::open(&file).map_err(|e| e.to_string())?;
        Ok((img, ws, ms))
    }
}

fn ps(script: &str) -> BodyResult<String> {
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output()
        .map_err(|e| format!("powershell çalıştırılamadı: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "powershell başarısız".into()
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

impl Body for WindowsBody {
    fn monitors(&self) -> BodyResult<Vec<Monitor>> {
        {
            let guard = self.monitors_cache.lock_safe();
            if let Some((t, ref ms)) = *guard {
                if t.elapsed() < Duration::from_secs(3) && !ms.is_empty() {
                    return Ok(ms.clone());
                }
            }
        }
        let native = win32::enum_monitors();
        if !native.is_empty() {
            *self.monitors_cache.lock_safe() = Some((Instant::now(), native.clone()));
            return Ok(native);
        }
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$out = @()
foreach ($s in [System.Windows.Forms.Screen]::AllScreens) {
  $out += [PSCustomObject]@{
    name = ($s.DeviceName -replace '^\\\\\.\\', '')
    x = $s.Bounds.X
    y = $s.Bounds.Y
    width = $s.Bounds.Width
    height = $s.Bounds.Height
    primary = [bool]$s.Primary
  }
}
ConvertTo-Json -InputObject @($out) -Compress
"#;
        let raw = ps(script)?;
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
        let app_q = app.unwrap_or("").replace('\'', "''").to_lowercase();
        let q = query.unwrap_or("").replace('\'', "''").to_lowercase();
        let lim = max_nodes.clamp(10, 200);
        let script = format!(
            r#"
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VyraDpiSnap {{ [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); }}' -ErrorAction SilentlyContinue
try {{ [void][VyraDpiSnap]::SetProcessDpiAwarenessContext([IntPtr](-4)) }} catch {{}}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$target = $null
if ('{app_q}' -ne '') {{
  $wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($w in $wins) {{
    if ($w.Current.Name.ToLower().Contains('{app_q}')) {{ $target = $w; break }}
  }}
}}
if (-not $target) {{
  $f = [System.Windows.Automation.AutomationElement]::FocusedElement
  $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
  while ($f -and $walker.GetParent($f) -ne $root) {{ $f = $walker.GetParent($f) }}
  $target = $f
}}
$out = @()
if ($target) {{
  $els = $target.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($e in $els) {{
    if ($out.Count -ge {lim}) {{ break }}
    $name = $e.Current.Name
    if ([string]::IsNullOrWhiteSpace($name)) {{ continue }}
    $role = $e.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
    if ('{q}' -ne '' -and -not $name.ToLower().Contains('{q}') -and -not $role.ToLower().Contains('{q}')) {{ continue }}
    $r = $e.Current.BoundingRectangle
    if ([double]::IsInfinity($r.X) -or $r.Width -lt 4 -or $r.Height -lt 4) {{ continue }}
    $out += [PSCustomObject]@{{ role = $role; name = $name.Substring(0, [Math]::Min(80, $name.Length)); x = [int]$r.X; y = [int]$r.Y; w = [int]$r.Width; h = [int]$r.Height }}
  }}
}}
ConvertTo-Json -InputObject $out -Compress
"#
        );
        let raw = ps(&script)?;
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
        let (down, up, reps) = match button {
            Button::Left => (win32::MOUSEEVENTF_LEFTDOWN, win32::MOUSEEVENTF_LEFTUP, 1),
            Button::Right => (win32::MOUSEEVENTF_RIGHTDOWN, win32::MOUSEEVENTF_RIGHTUP, 1),
            Button::Double => (win32::MOUSEEVENTF_LEFTDOWN, win32::MOUSEEVENTF_LEFTUP, 2),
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
        for i in 0..reps {
            win32::mouse_btn(down, 0);
            std::thread::sleep(Duration::from_millis(12));
            win32::mouse_btn(up, 0);
            if i + 1 < reps {
                std::thread::sleep(Duration::from_millis(40));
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
        win32::set_cursor_pos(from.0, from.1);
        *self.last_pos.lock_safe() = Some(from);
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x: from.0,
                y: from.1,
                btn: "left".into(),
            });
        }
        win32::mouse_btn(win32::MOUSEEVENTF_LEFTDOWN, 0);
        std::thread::sleep(Duration::from_millis(16));
        let res = self.glide_native(from, to, fx, true, Some(t0));
        win32::mouse_btn(win32::MOUSEEVENTF_LEFTUP, 0);
        res
    }

    fn type_text(&self, text: &str) -> BodyResult<()> {
        let escaped = text.replace('\'', "''");
        let script = format!(
            "Set-Clipboard -Value '{escaped}'; Start-Sleep -Milliseconds 30; Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('^v')"
        );
        ps(&script).map(|_| ())
    }

    fn key(&self, combo: &str) -> BodyResult<()> {
        let (mods, key) = parse_combo(combo).ok_or_else(|| format!("geçersiz tuş: {combo}"))?;
        let mut prefix = String::new();
        for m in &mods {
            match m.as_str() {
                "ctrl" | "control" => prefix.push('^'),
                "shift" => prefix.push('+'),
                "alt" => prefix.push('%'),
                _ => {}
            }
        }
        let body = match key.as_str() {
            "enter" | "return" => "{ENTER}".to_string(),
            "tab" => "{TAB}".to_string(),
            "escape" | "esc" => "{ESC}".to_string(),
            "backspace" => "{BACKSPACE}".to_string(),
            "delete" | "del" => "{DELETE}".to_string(),
            "insert" | "ins" => "{INSERT}".to_string(),
            "space" => " ".to_string(),
            "up" => "{UP}".to_string(),
            "down" => "{DOWN}".to_string(),
            "left" => "{LEFT}".to_string(),
            "right" => "{RIGHT}".to_string(),
            "home" => "{HOME}".to_string(),
            "end" => "{END}".to_string(),
            "pageup" | "pgup" => "{PGUP}".to_string(),
            "pagedown" | "pgdn" => "{PGDN}".to_string(),
            "plus" | "add" => "{+}".to_string(),
            "equal" => "=".to_string(),
            "minus" | "subtract" => "-".to_string(),
            "multiply" => "{MULTIPLY}".to_string(),
            "divide" => "{DIVIDE}".to_string(),
            k if k.starts_with('f')
                && k.len() >= 2
                && k[1..].chars().all(|c| c.is_ascii_digit()) =>
            {
                format!("{{{}}}", k.to_ascii_uppercase())
            }
            k if k.len() == 1 && "+^%~(){}".contains(k) => format!("{{{k}}}"),
            k => k.to_string(),
        };
        let send = format!("{prefix}{body}").replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{send}')"
        );
        ps(&script).map(|_| ())
    }

    fn scroll(&self, dir: Dir, amount: u32) -> BodyResult<()> {
        let delta = (amount.clamp(1, 20) as i32) * 120;
        let (flag, val) = match dir {
            Dir::Up => (win32::MOUSEEVENTF_WHEEL, delta),
            Dir::Down => (win32::MOUSEEVENTF_WHEEL, -delta),
            Dir::Right => (win32::MOUSEEVENTF_HWHEEL, delta),
            Dir::Left => (win32::MOUSEEVENTF_HWHEEL, -delta),
        };
        win32::mouse_btn(flag, val);
        Ok(())
    }
}

/// Windows fiziksel fare dokunuş izleyici: düşük seviye `WH_MOUSE_LL` kancası (`LLMHF_INJECTED` bayraklı
/// veya `dwExtraInfo == 0x56595241` sanal olayları atlar; yalnız gerçek fiziksel el hareket/tıklamasını bildirir).
pub fn watch_user_mouse(on_touch: impl Fn() + Send + Sync + 'static) {
    let script = r#"
Add-Type -TypeDefinition @"
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class VyraMouseWatch {
  private delegate IntPtr HookProc(int nCode, IntPtr wParam, IntPtr lParam);
  [StructLayout(LayoutKind.Sequential)] struct POINT { public int x; public int y; }
  [StructLayout(LayoutKind.Sequential)] struct MSLLHOOKSTRUCT {
    public POINT pt; public uint mouseData; public uint flags; public uint time; public UIntPtr dwExtraInfo;
  }
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int idHook, HookProc lpfn, IntPtr hMod, uint dwThreadId);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string lpModuleName);
  [DllImport("user32.dll")] static extern bool GetMessage(out IntPtr msg, IntPtr hWnd, uint min, uint max);
  static int lastX = int.MinValue, lastY = int.MinValue, acc = 0;
  static long winTick = 0, fireTick = 0;
  static HookProc proc;
  static IntPtr hook;
  public static void Run() {
    proc = (code, wp, lp) => {
      if (code >= 0) {
        var info = (MSLLHOOKSTRUCT)Marshal.PtrToStructure(lp, typeof(MSLLHOOKSTRUCT));
        if ((info.flags & 1u) == 0 && info.dwExtraInfo != (UIntPtr)0x56595241u) {
          long now = Environment.TickCount;
          if (now - winTick > 320) { acc = 0; winTick = now; }
          int msg = wp.ToInt32();
          bool hit = (msg == 0x0201 || msg == 0x0204 || msg == 0x0207);
          if (msg == 0x0200) {
            if (lastX != int.MinValue) acc += Math.Abs(info.pt.x - lastX) + Math.Abs(info.pt.y - lastY);
            lastX = info.pt.x; lastY = info.pt.y;
            if (acc >= 28) hit = true;
          }
          if (hit && now - fireTick > 350) { acc = 0; fireTick = now; Console.WriteLine("TOUCH"); Console.Out.Flush(); }
        }
      }
      return CallNextHookEx(hook, code, wp, lp);
    };
    using (var p = Process.GetCurrentProcess())
      hook = SetWindowsHookEx(14, proc, GetModuleHandle(p.MainModule.ModuleName), 0);
    IntPtr m;
    while (GetMessage(out m, IntPtr.Zero, 0, 0)) {}
  }
}
"@
[VyraMouseWatch]::Run()
"#;
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;
        let Ok(mut child) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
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
