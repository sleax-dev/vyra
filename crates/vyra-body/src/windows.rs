//! Windows yerel beden: PowerShell + .NET (`System.Windows.Forms`, `System.Drawing`, `UIAutomationClient`,
//! Win32 `user32.dll` P/Invoke) ve ortak cetvelli kodlayıcı (`shot.rs`). Ek sistem kurulumu gerektirmez.
use crate::shot::{self, Region, MAX, MULTI_MAX};
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use vyra_core::body::{parse_combo, Body, BodyResult, Button, Dir, Monitor, Node, Shot, Target};

pub struct WindowsBody {
    nodes: Mutex<HashMap<u32, (i32, i32)>>,
    last_pos: Mutex<Option<(i32, i32)>>,
}

impl WindowsBody {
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
        let file = dir.path().join("win.png");
        let path_ps = file.display().to_string().replace('\'', "''");
        let script = format!(
            r#"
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

const WIN32_MOUSE_TYPE: &str = r#"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class VyraInput {
  public static readonly UIntPtr TAG = (UIntPtr)0x56595241u;
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, UIntPtr dwExtraInfo);
  public static void Glide(int x0, int y0, int x1, int y1, int steps, int ms) {
    if (steps <= 1) { SetCursorPos(x1, y1); return; }
    for (int i = 1; i <= steps; i++) {
      double t = (double)i / steps, e = 1.0 - Math.Pow(1.0 - t, 3.0);
      SetCursorPos((int)Math.Round(x0 + (x1 - x0) * e), (int)Math.Round(y0 + (y1 - y0) * e));
      if (ms > 0) Thread.Sleep(ms);
    }
  }
}
"@
"#;

impl Body for WindowsBody {
    fn monitors(&self) -> BodyResult<Vec<Monitor>> {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$out = @()
$i = 1
foreach ($s in [System.Windows.Forms.Screen]::AllScreens) {
  $out += [PSCustomObject]@{
    name = ($s.DeviceName -replace '^\\\\\.\\', '')
    x = $s.Bounds.X
    y = $s.Bounds.Y
    width = $s.Bounds.Width
    height = $s.Bounds.Height
    primary = [bool]$s.Primary
  }
  $i++
}
ConvertTo-Json -InputObject $out -Compress
"#;
        let raw = ps(script)?;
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
        let app_q = app.unwrap_or("").replace('\'', "''").to_lowercase();
        let q = query.unwrap_or("").replace('\'', "''").to_lowercase();
        let lim = max_nodes.clamp(10, 200);
        let script = format!(
            r#"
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
        let mut cache = self.nodes.lock().unwrap();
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
        let prev = *self.last_pos.lock().unwrap();
        let start = prev.unwrap_or(((x - 120).max(16), (y - 70).max(16)));
        let (steps, step_ms) = if fx { Self::glide_params() } else { (1, 0) };
        let btn_name = match button {
            Button::Left => "left",
            Button::Right => "right",
            Button::Double => "double",
        };
        let (down, up, reps) = match button {
            Button::Left => (0x0002u32, 0x0004u32, 1),
            Button::Right => (0x0008u32, 0x0010u32, 1),
            Button::Double => (0x0002u32, 0x0004u32, 2),
        };
        if fx && steps > 1 {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Move {
                x: start.0,
                y: start.1,
            });
            self.emit_fx_glide(start, (x, y), steps, step_ms, false);
        }
        let move_script = format!(
            "{WIN32_MOUSE_TYPE}\n[VyraInput]::Glide({}, {}, {x}, {y}, {steps}, {step_ms})",
            start.0, start.1
        );
        ps(&move_script)?;
        *self.last_pos.lock().unwrap() = Some((x, y));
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
        let click_script = format!(
            "{WIN32_MOUSE_TYPE}\nfor ($i=0; $i -lt {reps}; $i++) {{ [VyraInput]::mouse_event({down}, 0, 0, 0, [VyraInput]::TAG); [VyraInput]::mouse_event({up}, 0, 0, 0, [VyraInput]::TAG); Start-Sleep -Milliseconds 35 }}"
        );
        ps(&click_script).map(|_| ())
    }

    fn hover(&self, target: Target) -> BodyResult<()> {
        let (x, y) = self.resolve_target(target)?;
        let fx = vyra_core::cursor_fx::enabled();
        let prev = *self.last_pos.lock().unwrap();
        let start = prev.unwrap_or(((x - 120).max(16), (y - 70).max(16)));
        let (steps, step_ms) = if fx { Self::glide_params() } else { (1, 0) };
        if fx && steps > 1 {
            self.emit_fx_glide(start, (x, y), steps, step_ms, false);
        }
        let script = format!(
            "{WIN32_MOUSE_TYPE}\n[VyraInput]::Glide({}, {}, {x}, {y}, {steps}, {step_ms})",
            start.0, start.1
        );
        let r = ps(&script).map(|_| ());
        *self.last_pos.lock().unwrap() = Some((x, y));
        r
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> BodyResult<()> {
        let fx = vyra_core::cursor_fx::enabled();
        let steps = if fx { 16 } else { 8 };
        if fx {
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Click {
                x: from.0,
                y: from.1,
                btn: "left".into(),
            });
            self.emit_fx_glide(from, to, steps, 14, true);
        }
        let script = format!(
            r#"
{WIN32_MOUSE_TYPE}
[VyraInput]::SetCursorPos({}, {}) | Out-Null
[VyraInput]::mouse_event(0x0002, 0, 0, 0, [VyraInput]::TAG)
[VyraInput]::Glide({}, {}, {}, {}, {steps}, 14)
[VyraInput]::mouse_event(0x0004, 0, 0, 0, [VyraInput]::TAG)
"#,
            from.0, from.1, from.0, from.1, to.0, to.1
        );
        let r = ps(&script).map(|_| ());
        *self.last_pos.lock().unwrap() = Some(to);
        r
    }

    fn type_text(&self, text: &str) -> BodyResult<()> {
        let escaped = text.replace('\'', "''");
        let script = format!(
            "Set-Clipboard -Value '{escaped}'; Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('^v')"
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
            "space" => " ".to_string(),
            "up" => "{UP}".to_string(),
            "down" => "{DOWN}".to_string(),
            "left" => "{LEFT}".to_string(),
            "right" => "{RIGHT}".to_string(),
            "home" => "{HOME}".to_string(),
            "end" => "{END}".to_string(),
            "pageup" => "{PGUP}".to_string(),
            "pagedown" => "{PGDN}".to_string(),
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
            Dir::Up => (0x0800u32, delta),
            Dir::Down => (0x0800u32, -delta),
            Dir::Right => (0x01000u32, delta),
            Dir::Left => (0x01000u32, -delta),
        };
        let script = format!(
            "{WIN32_MOUSE_TYPE}\n[VyraInput]::mouse_event({flag}, 0, 0, {val}, [VyraInput]::TAG)"
        );
        ps(&script).map(|_| ())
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
