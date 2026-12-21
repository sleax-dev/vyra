//! Odaktaki pencere ve açık pencere listesi. KWin betiği her değişimde uygulamaya bildirir, uygulama
//! `<veri>/focus` ve `<veri>/windows.json` dosyalarına yazar; MCP sunucusu ve AT-SPI katmanı okur.
//! Amaç: (1) odak başka pencereye geçtiyse yazı oraya gitmesin, (2) Wayland'da pencereye göre gelen
//! erişilebilirlik koordinatları gerçek ekran konumuna çevrilsin, (3) ajan doğru pencereye odaklanabilsin.
use crate::ipc::data_dir;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub id: String,
    pub class: String,
    pub caption: String,
    pub output: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowInfo {
    pub id: String,
    pub class: String,
    pub caption: String,
    pub output: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// İstemci alanı (başlık çubuğu/kenarlık hariç): Wayland AT-SPI pencere içi koordinatları bununla hizalanır.
    pub cx: i32,
    pub cy: i32,
    pub cw: i32,
    pub ch: i32,
    pub active: bool,
    pub minimized: bool,
}

fn path() -> std::path::PathBuf {
    data_dir().join("focus")
}

fn windows_path() -> std::path::PathBuf {
    data_dir().join("windows.json")
}

fn atomic_write(p: &std::path::Path, content: &str) {
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension(format!("tmp.{}", std::process::id()));
    if std::fs::write(&tmp, content).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub fn write(id: &str, class: &str, caption: &str) {
    write_with_output(id, class, caption, "");
}

pub fn write_with_output(id: &str, class: &str, caption: &str, output: &str) {
    write_at(&path(), id, class, caption, output);
}

fn write_at(p: &std::path::Path, id: &str, class: &str, caption: &str, output: &str) {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    atomic_write(
        p,
        &format!(
            "{}\t{}\t{}\t{}",
            clean(id),
            clean(class),
            clean(caption),
            clean(output)
        ),
    );
}

pub fn write_windows_json(json: &str) {
    // Geçerli JSON değilse eski sağlam listeyi ezme.
    if serde_json::from_str::<Vec<WindowInfo>>(json).is_ok() {
        atomic_write(&windows_path(), json);
    }
}

pub fn read_windows() -> Vec<WindowInfo> {
    let cached: Vec<WindowInfo> = std::fs::read_to_string(windows_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !cached.is_empty() {
        return cached;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(v) = linux_fallback_windows() {
            return v;
        }
    }
    #[cfg(target_os = "macos")]
    {
        let js = r#"
const se = Application('System Events');
const out = [];
for (const p of se.applicationProcesses.whose({backgroundOnly: false})()) {
  try {
    const name = p.name();
    const active = p.frontmost();
    for (const w of p.windows()) {
      const pos = w.position(); const sz = w.size();
      out.push({ id: name + ':' + w.name(), class: name, caption: String(w.name() || name), output: 'Display-1', x: Math.round(pos[0]), y: Math.round(pos[1]), w: Math.round(sz[0]), h: Math.round(sz[1]), active, minimized: false });
    }
  } catch (_) {}
}
JSON.stringify(out);
"#;
        if let Ok(o) = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", js])
            .output()
        {
            if o.status.success() {
                if let Ok(v) = serde_json::from_slice::<Vec<WindowInfo>>(&o.stdout) {
                    return v;
                }
            }
        }
    }
    #[cfg(windows)]
    {
        let ps = r#"
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VyraWinInfo { [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L; public int T; public int R; public int B; } [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r); [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h); }' -ErrorAction SilentlyContinue
try { [void][VyraWinInfo]::SetProcessDpiAwarenessContext([IntPtr](-4)) } catch {}
Add-Type -AssemblyName System.Windows.Forms
$fg = [VyraWinInfo]::GetForegroundWindow()
$out = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle } | ForEach-Object {
  $h = $_.MainWindowHandle
  $r = New-Object VyraWinInfo+RECT
  [void][VyraWinInfo]::GetWindowRect($h, [ref]$r)
  $w = [Math]::Max(0, $r.R - $r.L)
  $ht = [Math]::Max(0, $r.B - $r.T)
  $mon = ([System.Windows.Forms.Screen]::FromHandle($h).DeviceName -replace '^\\\\\.\\', '')
  if ([string]::IsNullOrWhiteSpace($mon)) { $mon = 'DISPLAY1' }
  [PSCustomObject]@{
    id = [string]$_.Id; class = $_.ProcessName; caption = $_.MainWindowTitle; output = $mon;
    x = $r.L; y = $r.T; w = $w; h = $ht;
    cx = $r.L; cy = $r.T; cw = $w; ch = $ht;
    active = ($h -eq $fg); minimized = [bool][VyraWinInfo]::IsIconic($h)
  }
}
ConvertTo-Json -InputObject @($out) -Compress
"#;
        if let Ok(o) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .output()
        {
            if o.status.success() {
                if let Ok(v) = serde_json::from_slice::<Vec<WindowInfo>>(&o.stdout) {
                    return v;
                }
            }
        }
    }
    cached
}

/// Uygulama kapanırken: eski kayıt yanlış uyarıya yol açmasın.
pub fn clear() {
    let _ = std::fs::remove_file(path());
    let _ = std::fs::remove_file(windows_path());
}

/// Odaktaki pencereyi döner: Linux/KDE'de KWin dosyasından, Windows/macOS/diğer ortamlarda
/// etkin pencere listesinden (app korumalarının her OS'ta çalışması için).
pub fn read() -> Option<Focus> {
    if let Some(f) = read_at(&path()) {
        return Some(f);
    }
    #[cfg(not(target_os = "linux"))]
    {
        if let Some(w) = read_windows().into_iter().find(|w| w.active) {
            return Some(Focus {
                id: w.id,
                class: w.class,
                caption: w.caption,
                output: w.output,
            });
        }
    }
    None
}

fn read_at(p: &std::path::Path) -> Option<Focus> {
    let s = std::fs::read_to_string(p).ok()?;
    let mut it = s.splitn(4, '\t');
    let f = Focus {
        id: it.next()?.into(),
        class: it.next()?.into(),
        caption: it.next().unwrap_or("").into(),
        output: it.next().unwrap_or("").into(),
    };
    (!f.id.is_empty()).then_some(f)
}

/// Ad, sınıf veya kimliğe göre en iyi eşleşen pencere (Vyra panelini hariç tutar, açıkça istenmedikçe).
pub fn find_window<'a>(wins: &'a [WindowInfo], query: &str) -> Option<&'a WindowInfo> {
    let q_raw = query.trim();
    if q_raw.is_empty() {
        return None;
    }
    if let Some(w) = wins.iter().find(|w| w.id == q_raw) {
        return Some(w);
    }
    let q = crate::launch::fold(q_raw);
    if q.is_empty() {
        return None;
    }
    let want_vyra = q.contains("vyra");
    let tokens: Vec<String> = q_raw
        .split_whitespace()
        .map(crate::launch::fold)
        .filter(|t| {
            t.len() >= 2
                && !matches!(
                    t.as_str(),
                    "browser" | "tarayici" | "app" | "uygulama" | "pencere" | "window"
                )
        })
        .collect();
    let mut best: Option<(i32, &WindowInfo)> = None;
    for w in wins {
        let fc = crate::launch::fold(&w.class);
        let ft = crate::launch::fold(&w.caption);
        if !want_vyra && fc.contains("vyra") {
            continue;
        }
        let mut s = 0i32;
        if fc == q || ft == q {
            s = 100;
        } else if fc.contains(&q) || ft.contains(&q) {
            s = 80;
        } else if (!fc.is_empty() && fc.len() >= 2 && q.contains(&fc))
            || (!tokens.is_empty()
                && tokens
                    .iter()
                    .any(|tok| fc.contains(tok) || ft.contains(tok)))
        {
            s = 60;
        }
        if s > 0 {
            if !w.minimized {
                s += 5;
            }
            if w.active {
                s += 2;
            }
            if best.is_none_or(|(bs, _)| s > bs) {
                best = Some((s, w));
            }
        }
    }
    best.map(|(_, w)| w)
}

/// Uygulamanın D-Bus servisi üzerinden KWin'de bir pencereyi öne getirip odaklar (Linux/KDE).
pub fn activate_window(target: &str) -> Result<String, String> {
    window_action(target, "focus", None)
}

/// Pencere işlemi (`focus`, `close`, `minimize`, `maximize`, `move`, `tile_*`):
/// Linux (KWin → Hyprland → Sway → X11 wmctrl), macOS (AppleScript/JXA), Windows (Win32).
pub fn window_action(target: &str, action: &str, monitor: Option<&str>) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(conn) = zbus::blocking::Connection::session() {
            if let Ok(proxy) = zbus::blocking::Proxy::new(
                &conn,
                "app.vyra.desktop.Pill",
                "/app/vyra/Pill",
                "app.vyra.Pill",
            ) {
                if let Ok(res) = proxy
                    .call::<_, _, String>("WindowAction", &(target, action, monitor.unwrap_or("")))
                {
                    return match res.strip_prefix("ERR:") {
                        Some(err) => Err(err.to_string()),
                        None => Ok(res),
                    };
                }
            }
        }
        linux_fallback_window_action(target, action)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = monitor;
        let t_js = serde_json::to_string(target).map_err(|e| e.to_string())?;
        let act = action.trim().to_lowercase();
        let tile_js = |fx: &str, fy: &str, fw: &str, fh: &str| {
            format!(
                "ObjC.import('AppKit'); const s = $.NSScreen.mainScreen; const sf = s.frame; const vf = s.visibleFrame; const topY = sf.size.height - vf.origin.y - vf.size.height; const p = Application('System Events').processes[{t_js}]; p.frontmost = true; p.windows[0].position = [Math.round(vf.origin.x + vf.size.width * {fx}), Math.round(topY + vf.size.height * {fy})]; p.windows[0].size = [Math.round(vf.size.width * {fw}), Math.round(vf.size.height * {fh})]; 'tiled'"
            )
        };
        let script = match act.as_str() {
            "focus" | "" => format!("Application({t_js}).activate(); 'focused'"),
            "close" => format!("Application('System Events').processes[{t_js}].windows[0].actions['AXClose'].perform(); 'closed'"),
            "minimize" => format!("Application('System Events').processes[{t_js}].windows[0].miniaturized = true; 'minimized'"),
            "maximize" => tile_js("0", "0", "1", "1"),
            "tile_left" => tile_js("0", "0", "0.5", "1"),
            "tile_right" => tile_js("0.5", "0", "0.5", "1"),
            "tile_top" => tile_js("0", "0", "1", "0.5"),
            "tile_bottom" => tile_js("0", "0.5", "1", "0.5"),
            other => return Err(format!("macOS'ta desteklenmeyen pencere işlemi: {other}")),
        };
        let out = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
            .map_err(|e| format!("osascript hatası: {e}"))?;
        if out.status.success() {
            Ok(format!("{target} ({act}) tamam"))
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(windows)]
    {
        let t = target.replace('\'', "''");
        let mon_q = monitor.unwrap_or("").trim().replace('\'', "''");
        let act = action.trim().to_lowercase();
        let screen_sel = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $scr = $null; if ('{mon_q}' -ne '') {{ $scr = [System.Windows.Forms.Screen]::AllScreens | Where-Object {{ ($_.DeviceName -replace '^\\\\\\\\\\.\\\\', '') -ieq '{mon_q}' }} | Select-Object -First 1 }}; if (-not $scr) {{ $scr = [System.Windows.Forms.Screen]::FromHandle($h) }}; $wa = $scr.WorkingArea;"
        );
        let tile_cmd = |x: &str, y: &str, w: &str, h: &str| {
            format!(
                "{screen_sel} [VyraWin]::ShowWindow($h, 9); [VyraWin]::MoveWindow($h, [int]($wa.X + $wa.Width * {x}), [int]($wa.Y + $wa.Height * {y}), [int]($wa.Width * {w}), [int]($wa.Height * {h}), $true); [VyraWin]::BringWindowToTop($h); [VyraWin]::SetForegroundWindow($h)"
            )
        };
        let cmd: String = match act.as_str() {
            "focus" | "" => {
                "[VyraWin]::ShowWindow($h, 9); [VyraWin]::BringWindowToTop($h); [VyraWin]::SetForegroundWindow($h)".into()
            }
            "minimize" => "[VyraWin]::ShowWindow($h, 6)".into(),
            "maximize" => {
                format!("{screen_sel} [VyraWin]::ShowWindow($h, 9); [VyraWin]::MoveWindow($h, $wa.X, $wa.Y, $wa.Width, $wa.Height, $true); [VyraWin]::ShowWindow($h, 3); [VyraWin]::BringWindowToTop($h); [VyraWin]::SetForegroundWindow($h)")
            }
            "move" => tile_cmd("0.05", "0.05", "0.90", "0.90"),
            "close" => "$p.CloseMainWindow()".into(),
            "tile_left" => tile_cmd("0", "0", "0.5", "1"),
            "tile_right" => tile_cmd("0.5", "0", "0.5", "1"),
            "tile_top" => tile_cmd("0", "0", "1", "0.5"),
            "tile_bottom" => tile_cmd("0", "0.5", "1", "0.5"),
            "tile_tl" => tile_cmd("0", "0", "0.5", "0.5"),
            "tile_tr" => tile_cmd("0.5", "0", "0.5", "0.5"),
            "tile_bl" => tile_cmd("0", "0.5", "0.5", "0.5"),
            "tile_br" => tile_cmd("0.5", "0.5", "0.5", "0.5"),
            other => return Err(format!("Windows'ta desteklenmeyen pencere işlemi: {other}")),
        };
        let ps = format!(
            r#"
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VyraWin {{ [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v); [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint); }}' -ErrorAction SilentlyContinue
try {{ [void][VyraWin]::SetProcessDpiAwarenessContext([IntPtr](-4)) }} catch {{}}
$p = Get-Process | Where-Object {{ $_.MainWindowHandle -ne 0 -and ($_.ProcessName -like '*{t}*' -or $_.MainWindowTitle -like '*{t}*') }} | Select-Object -First 1
if (-not $p) {{ exit 1 }}
$h = $p.MainWindowHandle
{cmd} | Out-Null
"#
        );
        let st = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .status()
            .map_err(|e| e.to_string())?;
        if st.success() {
            Ok(format!("{target} ({act}) tamam"))
        } else {
            Err(format!("\"{target}\" penceresi bulunamadı"))
        }
    }
}

/// KDE dışı Linux masaüstleri (Hyprland, Sway, X11 wmctrl) için pencere listesi yedeği.
#[cfg(target_os = "linux")]
fn linux_fallback_windows() -> Option<Vec<WindowInfo>> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        if let Ok(o) = std::process::Command::new("hyprctl")
            .args(["clients", "-j"])
            .output()
        {
            if o.status.success() {
                let v = parse_hyprctl_clients(&String::from_utf8_lossy(&o.stdout));
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    if std::env::var_os("SWAYSOCK").is_some() {
        if let Ok(o) = std::process::Command::new("swaymsg")
            .args(["-t", "get_tree"])
            .output()
        {
            if o.status.success() {
                let v = parse_sway_tree(&String::from_utf8_lossy(&o.stdout));
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    if let Ok(o) = std::process::Command::new("wmctrl").args(["-lGx"]).output() {
        if o.status.success() {
            let v = parse_wmctrl_windows(&String::from_utf8_lossy(&o.stdout));
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn linux_fallback_window_action(target: &str, action: &str) -> Result<String, String> {
    let wins = read_windows();
    let w = find_window(&wins, target)
        .ok_or_else(|| format!("\"{target}\" ile eşleşen açık pencere bulunamadı"))?;
    let act = action.trim().to_lowercase();
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        let addr = format!("address:{}", w.id);
        let args: Vec<&str> = match act.as_str() {
            "focus" | "" => vec!["dispatch", "focuswindow", &addr],
            "close" => vec!["dispatch", "closewindow", &addr],
            "maximize" => vec!["dispatch", "fullscreen", "1"],
            other => {
                return Err(format!(
                    "Hyprland'da desteklenmeyen pencere işlemi: {other}"
                ))
            }
        };
        let st = std::process::Command::new("hyprctl")
            .args(&args)
            .status()
            .map_err(|e| format!("hyprctl çalıştırılamadı: {e}"))?;
        return st
            .success()
            .then(|| format!("{} (\"{}\") {act} tamam", w.class, w.caption))
            .ok_or_else(|| "hyprctl başarısız".into());
    }
    if std::env::var_os("SWAYSOCK").is_some() {
        let criteria = format!("[con_id={}]", w.id);
        let op = match act.as_str() {
            "focus" | "" => "focus",
            "close" => "kill",
            "maximize" => "fullscreen toggle",
            other => return Err(format!("Sway'de desteklenmeyen pencere işlemi: {other}")),
        };
        let st = std::process::Command::new("swaymsg")
            .arg(format!("{criteria} {op}"))
            .status()
            .map_err(|e| format!("swaymsg çalıştırılamadı: {e}"))?;
        return st
            .success()
            .then(|| format!("{} (\"{}\") {act} tamam", w.class, w.caption))
            .ok_or_else(|| "swaymsg başarısız".into());
    }
    let args: Vec<&str> = match act.as_str() {
        "focus" | "" => vec!["-i", "-a", &w.id],
        "close" => vec!["-i", "-c", &w.id],
        "maximize" => vec!["-i", "-r", &w.id, "-b", "add,maximized_vert,maximized_horz"],
        "minimize" => vec!["-i", "-r", &w.id, "-b", "add,hidden"],
        other => {
            return Err(format!(
                "X11/wmctrl'de desteklenmeyen pencere işlemi: {other}"
            ))
        }
    };
    let st = std::process::Command::new("wmctrl")
        .args(&args)
        .status()
        .map_err(|e| format!("pencere işlemi başarısız (KWin/Hyprland/Sway/wmctrl yok): {e}"))?;
    st.success()
        .then(|| format!("{} (\"{}\") {act} tamam", w.class, w.caption))
        .ok_or_else(|| "wmctrl başarısız".into())
}

#[cfg(any(target_os = "linux", test))]
pub fn parse_hyprctl_clients(json: &str) -> Vec<WindowInfo> {
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(json) else {
        return vec![];
    };
    arr.into_iter()
        .filter(|c| c["mapped"].as_bool() != Some(false))
        .map(|c| {
            let x = c["at"][0].as_i64().unwrap_or(0) as i32;
            let y = c["at"][1].as_i64().unwrap_or(0) as i32;
            let w = c["size"][0].as_i64().unwrap_or(0) as i32;
            let h = c["size"][1].as_i64().unwrap_or(0) as i32;
            WindowInfo {
                id: c["address"].as_str().unwrap_or("").to_string(),
                class: c["class"].as_str().unwrap_or("").to_string(),
                caption: c["title"].as_str().unwrap_or("").to_string(),
                output: c["monitor"]
                    .as_i64()
                    .map(|m| format!("mon-{m}"))
                    .unwrap_or_default(),
                x,
                y,
                w,
                h,
                cx: x,
                cy: y,
                cw: w,
                ch: h,
                active: c["focusHistoryID"].as_i64() == Some(0),
                minimized: c["hidden"].as_bool() == Some(true),
            }
        })
        .collect()
}

#[cfg(any(target_os = "linux", test))]
pub fn parse_sway_tree(json: &str) -> Vec<WindowInfo> {
    fn visit(node: &serde_json::Value, output: &str, out: &mut Vec<WindowInfo>) {
        let cur_out = if node["type"].as_str() == Some("output") {
            node["name"].as_str().unwrap_or(output)
        } else {
            output
        };
        let is_win = node["pid"].as_i64().is_some_and(|p| p > 0)
            && (node["app_id"].as_str().is_some()
                || node["window_properties"]["class"].as_str().is_some());
        if is_win {
            let r = &node["rect"];
            let x = r["x"].as_i64().unwrap_or(0) as i32;
            let y = r["y"].as_i64().unwrap_or(0) as i32;
            let w = r["width"].as_i64().unwrap_or(0) as i32;
            let h = r["height"].as_i64().unwrap_or(0) as i32;
            let class = node["app_id"]
                .as_str()
                .or_else(|| node["window_properties"]["class"].as_str())
                .unwrap_or("")
                .to_string();
            out.push(WindowInfo {
                id: node["id"].as_i64().unwrap_or(0).to_string(),
                class,
                caption: node["name"].as_str().unwrap_or("").to_string(),
                output: cur_out.to_string(),
                x,
                y,
                w,
                h,
                cx: x,
                cy: y,
                cw: w,
                ch: h,
                active: node["focused"].as_bool() == Some(true),
                minimized: node["visible"].as_bool() == Some(false),
            });
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(arr) = node[key].as_array() {
                for ch in arr {
                    visit(ch, cur_out, out);
                }
            }
        }
    }
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json) else {
        return vec![];
    };
    let mut out = Vec::new();
    visit(&root, "", &mut out);
    out
}

/// `wmctrl -lGx`: `<id> <desk> <x> <y> <w> <h> <wm_class> <host> <title...>`
#[cfg(any(target_os = "linux", test))]
pub fn parse_wmctrl_windows(text: &str) -> Vec<WindowInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(id), Some(_desk), Some(xs), Some(ys), Some(ws), Some(hs), Some(cls), Some(_host)) = (
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
        ) else {
            continue;
        };
        let caption = it.collect::<Vec<_>>().join(" ");
        let (Ok(x), Ok(y), Ok(w), Ok(h)) = (xs.parse(), ys.parse(), ws.parse(), hs.parse()) else {
            continue;
        };
        let class = cls.split('.').next_back().unwrap_or(cls).to_string();
        out.push(WindowInfo {
            id: id.to_string(),
            class,
            caption,
            output: String::new(),
            x,
            y,
            w,
            h,
            cx: x,
            cy: y,
            cw: w,
            ch: h,
            active: false,
            minimized: false,
        });
    }
    out
}

/// Yazmak güvenli mi. `seen`: ajanın son baktığı/tıkladığı andaki odak.
pub fn verdict(seen: Option<&str>, now: Option<&Focus>) -> Result<(), String> {
    let Some(now) = now else { return Ok(()) };
    if now.class.to_lowercase().contains("vyra") {
        return Err("Odak Vyra panelinde; yazmadım. Hedef pencereye tıkla ya da `focus_window` / `open` ile öne getir, sonra yaz.".into());
    }
    match seen {
        // Hiç bakmadan yazmak: odakta ne olduğu bilinmeden (Discord sohbeti olabilir) yazılmaz.
        None => Err("Önce ekrana bak (snapshot/screenshot) ya da hedefe tıkla; odakta ne olduğunu görmeden yazmadım.".into()),
        Some(s) if s != now.id => Err(format!(
            "Odak değişti (şimdi: {} \"{}\"); yazmadım. Ekrana bakıp (snapshot/screenshot) doğru pencereye odaklan, sonra yaz.",
            now.class,
            now.caption.chars().take(60).collect::<String>()
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: &str, class: &str) -> Focus {
        Focus {
            id: id.into(),
            class: class.into(),
            caption: "Sohbet".into(),
            output: "DP-2".into(),
        }
    }

    #[test]
    fn odak_kayarsa_yazilmaz() {
        assert!(verdict(None, None).is_ok(), "bilgi yoksa engelleme");
        assert!(verdict(Some("a"), Some(&f("a", "firefox"))).is_ok());
        assert!(
            verdict(None, Some(&f("a", "firefox"))).is_err(),
            "hiç bakmadan yazılmaz"
        );
        let e = verdict(Some("a"), Some(&f("b", "discord"))).unwrap_err();
        assert!(e.contains("discord"), "{e}");
        assert!(
            verdict(None, Some(&f("p", "vyra-app"))).is_err(),
            "panele asla yazma"
        );
    }

    #[test]
    fn dosya_yaz_oku() {
        let p = std::env::temp_dir().join(format!("vyra-focus-{}", std::process::id()));
        write_at(&p, "{1}", "org.kde.dolphin", "İndirilenler\tx", "DP-2");
        assert_eq!(
            read_at(&p),
            Some(Focus {
                id: "{1}".into(),
                class: "org.kde.dolphin".into(),
                caption: "İndirilenler x".into(),
                output: "DP-2".into(),
            })
        );
        let _ = std::fs::remove_file(&p);
        assert_eq!(read_at(&p), None);
    }

    #[test]
    fn pencere_eslestirme() {
        let wins = vec![
            WindowInfo {
                id: "{1}".into(),
                class: "zen".into(),
                caption: "YouTube — Zen Browser".into(),
                output: "DP-2".into(),
                w: 1920,
                h: 1080,
                ..Default::default()
            },
            WindowInfo {
                id: "{2}".into(),
                class: "discord-phoenix".into(),
                caption: "Discord".into(),
                output: "DP-2".into(),
                w: 1920,
                h: 1080,
                ..Default::default()
            },
            WindowInfo {
                id: "{3}".into(),
                class: "vyra-app".into(),
                caption: "Vyra".into(),
                output: "DP-2".into(),
                w: 460,
                h: 58,
                ..Default::default()
            },
        ];
        assert_eq!(
            find_window(&wins, "Zen Browser").map(|w| w.id.as_str()),
            Some("{1}")
        );
        assert_eq!(
            find_window(&wins, "Discord").map(|w| w.id.as_str()),
            Some("{2}")
        );
        assert_eq!(
            find_window(&wins, "{2}").map(|w| w.id.as_str()),
            Some("{2}")
        );
        assert_eq!(
            find_window(&wins, "YouTube").map(|w| w.id.as_str()),
            Some("{1}")
        );
    }

    #[test]
    fn hyprland_sway_wmctrl_pencere_ayristirma() {
        let h = r#"[{"address":"0x123","mapped":true,"at":[10,20],"size":[800,600],"class":"zen","title":"Docs","monitor":0,"focusHistoryID":0,"hidden":false}]"#;
        let hw = parse_hyprctl_clients(h);
        assert_eq!(hw.len(), 1);
        assert!(hw[0].active && hw[0].class == "zen" && hw[0].id == "0x123");

        let s = r#"{"type":"root","nodes":[{"type":"output","name":"DP-2","nodes":[{"id":42,"pid":999,"app_id":"firefox","name":"Home","focused":true,"visible":true,"rect":{"x":0,"y":0,"width":1920,"height":1080}}]}]}"#;
        let sw = parse_sway_tree(s);
        assert_eq!(sw.len(), 1);
        assert!(sw[0].active && sw[0].output == "DP-2" && sw[0].id == "42");

        let x = "0x01e00003  0 1080 26 1920 1054 discord.Discord arch Discord Friends\n";
        let xw = parse_wmctrl_windows(x);
        assert_eq!(xw.len(), 1);
        assert_eq!(xw[0].class, "Discord");
        assert_eq!(xw[0].caption, "Discord Friends");
        assert_eq!((xw[0].x, xw[0].w), (1080, 1920));
    }
}
