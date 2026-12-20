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
$out = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle } | ForEach-Object {
  [PSCustomObject]@{ id = [string]$_.Id; class = $_.ProcessName; caption = $_.MainWindowTitle; output = 'DISPLAY1'; x = 0; y = 0; w = 0; h = 0; active = $false; minimized = $false }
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

/// Bilinmiyorsa (KDE değil, uygulama çalışmıyor) `None`.
pub fn read() -> Option<Focus> {
    read_at(&path())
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

/// Pencere işlemi (`focus`, `close`, `minimize`, `maximize`, `move`): Linux (KWin), macOS (AppleScript/JXA), Windows (Win32).
pub fn window_action(target: &str, action: &str, monitor: Option<&str>) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
        let proxy = zbus::blocking::Proxy::new(
            &conn,
            "app.vyra.desktop.Pill",
            "/app/vyra/Pill",
            "app.vyra.Pill",
        )
        .map_err(|e| e.to_string())?;
        let res: String = proxy
            .call("WindowAction", &(target, action, monitor.unwrap_or("")))
            .map_err(|e| format!("pencere işlemi başarısız: {e}"))?;
        if let Some(err) = res.strip_prefix("ERR:") {
            Err(err.to_string())
        } else {
            Ok(res)
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = monitor;
        let t_js = serde_json::to_string(target).map_err(|e| e.to_string())?;
        let act = action.trim().to_lowercase();
        let script = match act.as_str() {
            "focus" | "" => format!("Application({t_js}).activate(); 'focused'"),
            "close" => format!("Application('System Events').processes[{t_js}].windows[0].actions['AXClose'].perform(); 'closed'"),
            "minimize" => format!("Application('System Events').processes[{t_js}].windows[0].miniaturized = true; 'minimized'"),
            "maximize" => format!("ObjC.import('AppKit'); const f = $.NSScreen.mainScreen.visibleFrame; const p = Application('System Events').processes[{t_js}]; p.frontmost = true; p.windows[0].position = [f.origin.x, 25]; p.windows[0].size = [f.size.width, f.size.height]; 'maximized'"),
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
        let _ = monitor;
        let t = target.replace('\'', "''");
        let act = action.trim().to_lowercase();
        let cmd = match act.as_str() {
            "focus" | "" => "[VyraWin]::ShowWindow($h, 9); [VyraWin]::SetForegroundWindow($h)",
            "minimize" => "[VyraWin]::ShowWindow($h, 6)",
            "maximize" => "[VyraWin]::ShowWindow($h, 3); [VyraWin]::SetForegroundWindow($h)",
            "close" => "$p.CloseMainWindow()",
            other => return Err(format!("Windows'ta desteklenmeyen pencere işlemi: {other}")),
        };
        let ps = format!(
            r#"
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class VyraWin {{ [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); }}'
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
}
