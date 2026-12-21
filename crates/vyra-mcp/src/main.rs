//! Vyra MCP sunucusu (stdio).
//! Araçlar: `listen`, `monitors`, `windows`, `focus_window`, `window_action`, `clipboard`, `snapshot`, `screenshot`,
//! `click`, `hover`, `drag`, `type_text`, `key`, `scroll`, `open`, `media`, `system`, `memory`, `wait`, `code`, `projects`, `consult`,
//! `act_batch`, `vyra_status`, `vyra_delegate`, `vyra_stop`.
//! Söz girişi: yerel jetonlu kapı (`vyra_core::ipc`). Uygulama kontrolü: yerel jetonlu RPC (`vyra_core::control`).
use vyra_core::LockExt;
mod code;
mod connect;
use std::{sync::Arc, time::Duration};

use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler, ServiceExt,
};
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use vyra_core::{
    body::{Body, BodyResult, Button, Dir, Target},
    ipc, Inbox,
};

const INSTRUCTIONS: &str = "Vyra OS & desktop automation tools (works from any AI client regardless of which AI is selected in Vyra App). Prefer headless tools (open, media, system, memory, focus_window, key) and snapshot+click before screenshot. Batch sequential UI steps (e.g. click + type_text + Enter, or focus_window + key + type_text) into a single `act_batch` call to cut latency. Use vyra_delegate to hand off a high-level manual desktop task to the running Vyra app.";

#[derive(Deserialize, schemars::JsonSchema)]
struct BatchStep {
    /// Action: focus_window | window_action | open | click | hover | type_text | key | scroll | wait | clipboard_write
    action: String,
    /// Target app/window/URL for focus_window/window_action/open, or expected app guard.
    target: Option<String>,
    /// Window op when action=window_action: focus|close|minimize|maximize|move|tile_top|tile_bottom|tile_left|tile_right|tile_tl|tile_tr|tile_bl|tile_br.
    op: Option<String>,
    /// Expected app guard for click/type_text (or specific app for open).
    app: Option<String>,
    /// Snapshot node id (for click/hover).
    id: Option<u32>,
    /// Global X (for click/hover).
    x: Option<i32>,
    /// Global Y (for click/hover).
    y: Option<i32>,
    /// Monitor name (with rx/ry 0..1000).
    monitor: Option<String>,
    /// Monitor normalized X (0..1000).
    rx: Option<u32>,
    /// Monitor normalized Y (0..1000).
    ry: Option<u32>,
    /// Mouse button for click: left|right|double.
    button: Option<String>,
    /// Text for type_text or clipboard_write.
    text: Option<String>,
    /// Clear field first (Ctrl+A + Backspace) for type_text.
    clear: Option<bool>,
    /// Press Enter after type_text.
    enter: Option<bool>,
    /// Paste immediately with Ctrl+V after clipboard_write.
    paste: Option<bool>,
    /// Key combo for key (e.g. Enter, ctrl+l, Escape).
    combo: Option<String>,
    /// Scroll direction: up|down|left|right.
    direction: Option<String>,
    /// Scroll steps (default 3).
    amount: Option<u32>,
    /// Wait milliseconds (max 2000).
    ms: Option<u64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ActBatchArgs {
    /// 1..=8 ordered atomic steps run in one turn (stops immediately on error, focus loss, or user touch).
    steps: Vec<BatchStep>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct DelegateArgs {
    /// Natural-language desktop/manual task to run through the running Vyra app.
    task: String,
    /// Calling AI client name for Vyra history (e.g. "antigravity", "claude", "gemini", "opencode").
    source: Option<String>,
    /// Wait for Vyra to finish and return its reply (default true).
    wait: Option<bool>,
    /// Max seconds to wait when wait=true (default 180, max 600).
    timeout_secs: Option<u64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ListenArgs {
    /// Max wait seconds (up to 600).
    seconds: Option<u64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct OpenArgs {
    /// App name, URL, URI, or file/folder path.
    target: String,
    /// Optional specific app (e.g. "Zen Browser").
    app: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MediaArgs {
    /// pause|play|toggle|next|previous|volume_up|volume_down|volume_set|mute|unmute|status
    action: String,
    /// 0..100 for volume_set.
    percent: Option<u32>,
    /// Target app/media title or "system".
    app: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ScreenshotArgs {
    /// Monitor ("DP-2", "DP-1", "auto", "all").
    monitor: Option<String>,
    /// 1:1 zoom center X.
    zoom_x: Option<i32>,
    /// 1:1 zoom center Y.
    zoom_y: Option<i32>,
    /// Previous `observation` id: if the screen is unchanged, only "unchanged" is returned (no image, saves tokens).
    since: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SnapshotArgs {
    /// App name (blank = focused).
    app: Option<String>,
    /// Text filter.
    query: Option<String>,
    /// Max nodes (default 150).
    max_nodes: Option<u32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct FocusWindowArgs {
    /// App, window title, or id.
    target: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct WindowActionArgs {
    /// App, window title, or id.
    target: String,
    /// focus|close|minimize|maximize|move|tile_top|tile_bottom|tile_left|tile_right|tile_tl|tile_tr|tile_bl|tile_br
    action: String,
    /// Target monitor for move or tile_* (e.g. "DP-1", "DP-2", "sol", "sag", "primary").
    monitor: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ClipboardArgs {
    /// read|write
    action: String,
    /// Text for write.
    text: Option<String>,
    /// If true, paste immediately with Ctrl+V.
    paste: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ClickArgs {
    /// snapshot node id.
    id: Option<u32>,
    /// Global X.
    x: Option<i32>,
    /// Global Y.
    y: Option<i32>,
    /// Monitor name (with rx/ry 0..1000).
    monitor: Option<String>,
    /// Monitor normalized X (0..1000).
    rx: Option<u32>,
    /// Monitor normalized Y (0..1000).
    ry: Option<u32>,
    /// Expected app guard.
    app: Option<String>,
    /// left|right|double
    button: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct HoverArgs {
    id: Option<u32>,
    x: Option<i32>,
    y: Option<i32>,
    monitor: Option<String>,
    rx: Option<u32>,
    ry: Option<u32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct DragArgs {
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CodeArgs {
    /// Registered project name.
    project: String,
    /// Coding task.
    task: String,
    /// light|medium|heavy
    level: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ConsultArgs {
    /// Question with context.
    question: String,
    /// medium|heavy
    level: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TypeArgs {
    text: String,
    /// Expected app guard.
    app: Option<String>,
    /// Clear field first (Ctrl+A + Backspace).
    clear: Option<bool>,
    /// Press Enter after typing.
    enter: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct KeyArgs {
    /// e.g. k, m, f, Enter, ctrl+Tab, ctrl+k, ctrl+l, ctrl+shift+t.
    combo: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ScrollArgs {
    /// up|down|left|right
    direction: String,
    /// Steps (default 3).
    amount: Option<u32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct WaitArgs {
    /// Milliseconds (max 3000).
    ms: u64,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SystemArgs {
    /// info|list_apps|find_file|kill_app|brightness|sleep|lock|shutdown|reboot
    action: String,
    /// Search query or app name.
    query: Option<String>,
    /// Start dir for find_file.
    dir: Option<String>,
    /// Brightness 5..100.
    percent: Option<u32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MemoryArgs {
    /// list|remember|remember_procedure|add_vocab|forget
    action: String,
    /// alias|contact|preference|app|fact (or app name for procedure).
    kind: Option<String>,
    /// Key, task name, or search query.
    key: Option<String>,
    /// Value, steps, or comma-separated STT vocab terms.
    value: Option<String>,
}

#[derive(Clone)]
struct Vyra {
    inbox: Arc<Inbox>,
    gate: Arc<std::sync::OnceLock<(u16, String)>>,
    body: Arc<dyn Body>,
    /// Ajanın son baktığı/tıkladığı andaki odak penceresi: yazmadan önce hâlâ o mu diye bakılır.
    seen: Arc<std::sync::Mutex<Option<String>>>,
    /// Paralel gelen ekran araçlarını sıraya sokar (click + key + screenshot aynı anda yarışırsa odak bozulmasın).
    action_lock: Arc<tokio::sync::Mutex<()>>,
    /// Aynı eylemin art arda tekrarını (flailing) keser; yalnız click/type_text/open/pencere araçları kullanır.
    repeat: Arc<std::sync::Mutex<vyra_core::guard::RepeatGuard>>,
    progress: Arc<std::sync::Mutex<vyra_core::guard::ProgressGuard>>,
    /// `--dry-run`: yan etkili araçlar hiçbir şey yapmadan "yapılmadı" notu döner (yeni bir istemciyi güvenle denemek için).
    dry: bool,
    /// `--internal` / `VYRA_INTERNAL=1`: `vyra-app` tarafından kendi iç ajanı için başlatıldı; öz-yineleme engellenir.
    internal: bool,
    tool_router: ToolRouter<Self>,
}

fn text(s: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(s)])
}

fn fail(s: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(s)])
}

/// Sistem oturumunu kilitleyen veya kapatan tehlikeli tuş birleşimlerini engeller (Clawd Cursor koruma listesi).
fn is_blocked_key(combo: &str) -> bool {
    let Some((mods, key)) = vyra_core::body::parse_combo(combo) else {
        return false;
    };
    let has = |m: &str| mods.iter().any(|x| x == m);
    let ctrl = has("ctrl") || has("control");
    let alt = has("alt");
    let sup = has("super") || has("meta") || has("win") || has("cmd");
    if matches!(key.as_str(), "power" | "sleep" | "sysrq") {
        return true;
    }
    if sup && key == "l" {
        return true;
    }
    if ctrl && alt && matches!(key.as_str(), "delete" | "del" | "backspace") {
        return true;
    }
    if ctrl
        && alt
        && key.starts_with('f')
        && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n))
    {
        return true;
    }
    false
}

/// Universal shortcut hints across desktop app categories (0-click accuracy).
fn app_shortcut_hint(text: &str) -> &'static str {
    let l = text.to_lowercase();
    if l.contains("discord") || l.contains("slack") || l.contains("teams") || l.contains("element")
    {
        " | hint: use snapshot(app) + click(id) for tabs/sections/profiles; Ctrl+K only for jumping to a named DM/channel"
    } else if l.contains("spotify")
        || l.contains("vlc")
        || l.contains("mpv")
        || l.contains("rhythmbox")
    {
        " | hint: use media tool for playback/volume; snapshot/screenshot for playlists/tabs"
    } else if l.contains("zen")
        || l.contains("firefox")
        || l.contains("chrome")
        || l.contains("brave")
        || l.contains("edge")
        || l.contains("vivaldi")
    {
        " | hint: Ctrl+Tab (tab), Ctrl+L (URL), Ctrl+Shift+T (reopen), Ctrl+F (find); web video: k/Space, m, f"
    } else if l.contains("whatsapp") || l.contains("whatsie") || l.contains("telegram") {
        " | hint: use snapshot(app, query) + click(id); Ctrl+F only for search"
    } else if l.contains("code")
        || l.contains("cursor")
        || l.contains("obsidian")
        || l.contains("zed")
        || l.contains("kate")
    {
        " | hint: Ctrl+P (open file), Ctrl+Shift+P (commands), Ctrl+S (save)"
    } else if l.contains("dolphin")
        || l.contains("nautilus")
        || l.contains("thunar")
        || l.contains("nemo")
    {
        " | hint: Ctrl+L (path), Ctrl+F (find), Alt+Left (back)"
    } else {
        ""
    }
}

/// Monitör + 0..1000 normalize veya ham küresel (x, y) koordinatı doğrulanmış küresel (x, y)'ye çözer.
fn resolve_xy(
    ms: &[vyra_core::body::Monitor],
    monitor: Option<&str>,
    rx: Option<u32>,
    ry: Option<u32>,
    x: Option<i32>,
    y: Option<i32>,
) -> Result<(i32, i32), String> {
    if let (Some(mon), Some(nx), Some(ny)) = (monitor.filter(|s| !s.trim().is_empty()), rx, ry) {
        if nx > 1000 || ny > 1000 {
            return Err(format!(
                "rx/ry 0..1000 aralığında olmalı (verilen: {nx},{ny})"
            ));
        }
        let active = vyra_core::focus::read().map(|f| f.output);
        #[cfg(target_os = "linux")]
        let found = vyra_body::linux::resolve_monitor(ms, mon, active.as_deref());
        #[cfg(not(target_os = "linux"))]
        let found = ms
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(mon))
            .or_else(|| ms.first());
        let m = found.ok_or_else(|| format!("\"{mon}\" monitörü bulunamadı"))?;
        let gx = m.x + ((m.width.saturating_sub(1)) as i64 * nx as i64 / 1000) as i32;
        let gy = m.y + ((m.height.saturating_sub(1)) as i64 * ny as i64 / 1000) as i32;
        return Ok((gx, gy));
    }
    let (Some(gx), Some(gy)) = (x, y) else {
        return Err("id, (x, y) veya (monitor, rx, ry) ver".into());
    };
    if !ms.is_empty() {
        let on_any = ms
            .iter()
            .any(|m| gx >= m.x && gx < m.x + m.width && gy >= m.y && gy < m.y + m.height);
        if !on_any {
            let ranges: Vec<String> = ms
                .iter()
                .map(|m| {
                    format!(
                        "{}: x={}..{}, y={}..{}",
                        m.name,
                        m.x,
                        m.x + m.width,
                        m.y,
                        m.y + m.height
                    )
                })
                .collect();
            return Err(format!(
                "REDDEDİLDİ: ({gx},{gy}) hiçbir ekranın içinde değil (ölü bölge). Geçerli aralıklar: {}",
                ranges.join(" | ")
            ));
        }
    }
    Ok((gx, gy))
}

/// Tıklama öncesi güvenlik süzgeci:
/// 1) Vyra'nın kendi paneline asla tıklamaz,
/// 2) `expected_app` verildiyse hedef nokta gerçekten o uygulamanın penceresinde değilse tıklamayı REDDEDER!
fn guard_click_point(
    x: i32,
    y: i32,
    expected_app: Option<&str>,
    wins: &[vyra_core::focus::WindowInfo],
) -> Result<(), String> {
    let contains = |w: &vyra_core::focus::WindowInfo| {
        !w.minimized && x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h
    };
    if let Some(pill) = wins
        .iter()
        .find(|w| w.class.to_lowercase().contains("vyra") && w.w < 600 && contains(w))
    {
        return Err(format!(
            "REDDEDİLDİ: ({x},{y}) noktası Vyra'nın kendi panelinin üstünde ({},{},{}x{}); hedef uygulamaya tıkla.",
            pill.x, pill.y, pill.w, pill.h
        ));
    }
    let Some(want) = expected_app.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let fq = vyra_core::launch::fold(want);
    let matches_want = |w: &vyra_core::focus::WindowInfo| {
        let fc = vyra_core::launch::fold(&w.class);
        let ft = vyra_core::launch::fold(&w.caption);
        !fc.contains("vyra")
            && (fc.contains(&fq) || ft.contains(&fq) || (!fc.is_empty() && fq.contains(&fc)))
    };
    let matching_wins: Vec<&vyra_core::focus::WindowInfo> =
        wins.iter().filter(|w| matches_want(w)).collect();
    if matching_wins.is_empty() {
        return Ok(()); // Pencere listesi eksik/uygulama henüz listede değilse engelleme
    }
    if matching_wins.iter().any(|w| contains(w)) {
        return Ok(());
    }
    let hit = wins
        .iter()
        .find(|w| !w.class.to_lowercase().contains("vyra") && contains(w))
        .map(|w| {
            format!(
                "{} \"{}\" ({})",
                w.class,
                w.caption.chars().take(35).collect::<String>(),
                w.output
            )
        })
        .unwrap_or_else(|| "masaüstü".into());
    let target_desc: Vec<String> = matching_wins
        .iter()
        .map(|w| {
            format!(
                "{} ({}: x={}..{}, y={}..{})",
                w.class,
                w.output,
                w.x,
                w.x + w.w,
                w.y,
                w.y + w.h
            )
        })
        .collect();
    Err(format!(
        "REDDEDİLDİ (yanlış hedef koruması): ({x},{y}) noktası \"{want}\" değil, {hit} üstünde! \"{want}\" konumu: {}. Doğru monitör/koordinatı veya `monitor` + `rx`/`ry` (0..1000) kullan.",
        target_desc.join(", ")
    ))
}

fn focus_matches_app(expected_app: &str, focus: &vyra_core::focus::Focus) -> bool {
    let fq = vyra_core::launch::fold(expected_app);
    let fc = vyra_core::launch::fold(&focus.class);
    let ft = vyra_core::launch::fold(&focus.caption);
    fc.contains(&fq) || ft.contains(&fq) || (!fc.is_empty() && fq.contains(&fc))
}

/// Bayat gözlem koruması: son `screenshot`/`snapshot`/`click` anından sonra yeni bir pencere
/// öne gelip `(x, y)` noktasını kapladıysa (`app` koruması verilmemişken) tıklamayı reddeder.
fn guard_stale_click(
    x: i32,
    y: i32,
    expected_app: Option<&str>,
    seen_focus: Option<&str>,
    cur_focus: Option<&vyra_core::focus::Focus>,
    wins: &[vyra_core::focus::WindowInfo],
) -> Result<(), String> {
    if expected_app.is_some_and(|s| !s.trim().is_empty()) {
        return Ok(());
    }
    let (Some(prev), Some(cur)) = (seen_focus, cur_focus) else {
        return Ok(());
    };
    if prev == cur.id || cur.class.to_lowercase().contains("vyra") {
        return Ok(());
    }
    let covers_xy = wins.iter().any(|w| {
        w.id == cur.id && !w.minimized && x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h
    });
    if covers_xy {
        return Err(format!(
            "BAYAT GÖZLEM KORUMASI: son ekrana baktığından beri yeni bir pencere öne geldi ve ({x},{y}) noktası artık {} \"{}\" üstünde; önce `snapshot`/`screenshot` ile kontrol et veya `app` hedefini belirt.",
            cur.class,
            cur.caption.chars().take(40).collect::<String>()
        ));
    }
    Ok(())
}

/// Çapraz platform pano yazma: Linux (wl-copy / xclip), macOS (pbcopy), Windows (PowerShell Set-Clipboard).
fn clipboard_write(txt: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    {
        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("pbcopy çalıştırılamadı: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(txt.as_bytes()).map_err(|e| e.to_string())?;
        }
        let _ = child.wait();
        return Ok(());
    }
    #[cfg(windows)]
    {
        let esc = txt.replace('\'', "''");
        let st = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("Set-Clipboard -Value '{esc}'"),
            ])
            .status()
            .map_err(|e| format!("Set-Clipboard çalıştırılamadı: {e}"))?;
        return st
            .success()
            .then_some(())
            .ok_or_else(|| "panoya yazılamadı".into());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let spawn_pipe = |prog: &str, args: &[&str]| -> Result<(), String> {
            let mut child = Command::new(prog)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("{prog} çalıştırılamadı: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(txt.as_bytes()).map_err(|e| e.to_string())?;
            }
            let _ = child.wait();
            Ok(())
        };
        spawn_pipe("wl-copy", &[]).or_else(|_| spawn_pipe("xclip", &["-selection", "clipboard"]))
    }
}

/// Çapraz platform pano okuma: Linux (wl-paste / xclip), macOS (pbpaste), Windows (PowerShell Get-Clipboard).
fn clipboard_read() -> Result<String, String> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    {
        let o = Command::new("pbpaste")
            .output()
            .map_err(|e| format!("pbpaste çalıştırılamadı: {e}"))?;
        return Ok(if o.status.success() {
            String::from_utf8_lossy(&o.stdout)
                .chars()
                .take(4000)
                .collect()
        } else {
            "(pano boş)".into()
        });
    }
    #[cfg(windows)]
    {
        let o = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-Clipboard -Raw"])
            .output()
            .map_err(|e| format!("Get-Clipboard çalıştırılamadı: {e}"))?;
        return Ok(if o.status.success() {
            String::from_utf8_lossy(&o.stdout)
                .chars()
                .take(4000)
                .collect()
        } else {
            "(pano boş)".into()
        });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = Command::new("wl-paste")
            .arg("--no-newline")
            .output()
            .or_else(|_| {
                Command::new("xclip")
                    .args(["-o", "-selection", "clipboard"])
                    .output()
            })
            .map_err(|e| format!("pano okunamadı: {e}"))?;
        Ok(if out.status.success() {
            String::from_utf8_lossy(&out.stdout)
                .chars()
                .take(4000)
                .collect()
        } else {
            "(pano boş)".into()
        })
    }
}

/// Masaüstünü süren bir aracın elinde tuttuğu iki kilit: süreç içi sıra (`action_lock`) ve süreçler
/// arası tek yazıcı (`runtime.lock`). Araç bitince ikisi de bırakılır.
struct Acting {
    _order: tokio::sync::OwnedMutexGuard<()>,
    _claim: Option<vyra_core::guard::DesktopClaim>,
    /// Çağrının başladığı an (ms): bundan sonra kullanıcı durdurduysa eylem yarıda kesilir.
    started: u64,
}

/// Başka bir Vyra istemcisi masaüstünü sürüyorsa en çok bu kadar bekler.
const CLAIM_WAIT: Duration = Duration::from_secs(8);

/// Aynı eylem art arda tekrarlandığında modele dönen mesaj.
const STOPPED_MSG: &str = "DURDURULDU: kullanıcı Durdur'a bastı ya da kontrolü aldı; eylem yapılmadı. Kullanıcı yeni bir istek verene kadar devam etme.";
const PROGRESS_MSG: &str = "İLERLEME YOK: son 3 eylemden sonra ekran hiç değişmedi. Aynı yöntemi sürdürme; başka bir hedef, `snapshot` ya da farklı bir yol dene; çözemezsen kullanıcıya söyle.";
const REPEAT_MSG: &str = "TEKRAR ENGELLENDİ: aynı eylem art arda 4 kez denendi ve sonuç vermedi. Aynı şeyi bir daha deneme; önce `snapshot`/`screenshot` ile durumu yeniden oku, farklı bir hedef ya da yöntem seç; çözemezsen kullanıcıya söyle.";

/// `let _g = act!(self);`: kilitleri alır, alamazsa araçtan hata sonucu döner.
macro_rules! act {
    ($s:expr) => {
        match $s.act().await {
            Ok(g) => g,
            Err(e) => return Ok(fail(e)),
        }
    };
}

/// `dry!(self, "araç")`: kuru çalıştırmada araçtan not döndürüp çıkar.
macro_rules! dry {
    ($s:expr, $what:expr) => {
        if let Some(r) = $s.dry_note($what) {
            return Ok(r);
        }
    };
}

/// Kuru çalıştırmada engellenecek (gerçek yan etkisi olan) araç/eylem çiftleri; salt-okunur eylemler çalışır.
fn dry_mutates(tool: &str, action: &str) -> bool {
    let a = action.trim().to_lowercase();
    match tool {
        "system" => matches!(
            a.as_str(),
            "kill_app"
                | "kill"
                | "close_app"
                | "brightness"
                | "shutdown"
                | "poweroff"
                | "reboot"
                | "restart"
                | "sleep"
                | "suspend"
                | "lock"
        ),
        "media" => a != "status",
        "memory" => !matches!(a.as_str(), "list" | "search" | "get"),
        _ => true,
    }
}

#[tool_router]
impl Vyra {
    fn new(
        inbox: Arc<Inbox>,
        gate: Arc<std::sync::OnceLock<(u16, String)>>,
        body: Arc<dyn Body>,
    ) -> Self {
        Self {
            inbox,
            gate,
            body,
            seen: Default::default(),
            action_lock: Arc::new(tokio::sync::Mutex::new(())),
            repeat: Default::default(),
            progress: Default::default(),
            dry: false,
            internal: false,
            tool_router: Self::tool_router(),
        }
    }

    fn with_dry(mut self, dry: bool) -> Self {
        self.dry = dry;
        self
    }

    fn with_internal(mut self, internal: bool) -> Self {
        self.internal = internal;
        self
    }

    /// Kuru çalıştırmada yan etkili bir çağrı için dönecek not; gerçek modda `None`.
    fn dry_note(&self, what: &str) -> Option<CallToolResult> {
        self.dry.then(|| text(format!("DRY RUN (--dry-run): `{what}` gerçek modda çalışırdı; masaüstüne hiçbir şey yapılmadı.")))
    }

    /// Süreç içi sırayı ve süreçler arası tek yazıcı kilidini alır. Kilit dosyası açılamazsa
    /// (yazılamaz dizin) eylemler engellenmez, yalnız süreç içi sıra uygulanır.
    async fn act(&self) -> Result<Acting, String> {
        let started = vyra_core::cursor_fx::mark_action_start();
        let order = self.action_lock.clone().lock_owned().await;
        // Kullanıcının onay kartı açıkken model karta kendisi tıklayamasın (fiziksel onay kapısı).
        if vyra_core::confirm::pending().is_some() {
            return Err(vyra_core::confirm::INPUT_BLOCKED.into());
        }
        let dir = vyra_core::ipc::data_dir();
        let deadline = tokio::time::Instant::now() + CLAIM_WAIT;
        loop {
            match vyra_core::guard::DesktopClaim::try_acquire(&dir) {
                Ok(claim) => {
                    // Kilit beklerken kullanıcı Durdur'a bastıysa hiç başlama.
                    if vyra_core::cursor_fx::yielded_since(started) {
                        return Err(STOPPED_MSG.into());
                    }
                    return Ok(Acting {
                        _order: order,
                        _claim: Some(claim),
                        started,
                    });
                }
                Err(vyra_core::guard::ClaimError::Busy(_)) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err("Başka bir Vyra istemcisi şu anda masaüstünü kullanıyor; biraz sonra tekrar dene.".into());
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                Err(vyra_core::guard::ClaimError::Io(path, e)) => {
                    eprintln!("[vyra] {} kilidi açılamadı: {e}", path.display());
                    return Ok(Acting {
                        _order: order,
                        _claim: None,
                        started,
                    });
                }
            }
        }
    }

    /// `true` ise aynı eylem art arda çok kez denendi; araç eylemi yapmadan `REPEAT_MSG` dönmeli.
    fn repeated(&self, key: String) -> bool {
        self.repeat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .blocks(&key, std::time::Instant::now())
    }

    /// Ekranı değiştirmesi beklenen bir eylem yapıldı (ilerleme koruması için).
    fn progress_act(&self) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .acted();
    }

    fn saw(&self) {
        *self.seen.lock_safe() = vyra_core::focus::read().map(|f| f.id);
    }

    fn focus_ok(&self) -> Result<(), String> {
        let seen = self.seen.lock_safe().clone();
        vyra_core::focus::verdict(seen.as_deref(), vyra_core::focus::read().as_ref())
    }

    /// Yıkıcı eylemler (Shift+Delete, terminalde `rm -rf`/`sudo`) için fiziksel onay kartı açar ve
    /// `runtime.lock` tutmadan kullanıcının tıklama kararını bekler. Günlük eylemlerde çağrılmaz (0 ms).
    async fn gate_destructive(&self, kind: &str, detail: &str) -> Result<(), String> {
        if vyra_core::confirm::pending().is_some() {
            return Err(vyra_core::confirm::INPUT_BLOCKED.into());
        }
        let started = vyra_core::cursor_fx::mark_action_start();
        let p = vyra_core::confirm::request_with_detail(kind, detail)?;
        let id = p.id.clone();
        let approved = tokio::task::spawn_blocking(move || {
            vyra_core::confirm::wait_decision(
                &id,
                started,
                Duration::from_secs(vyra_core::confirm::TTL_SECS),
            )
        })
        .await
        .map_err(|e| e.to_string())??;
        if approved {
            Ok(())
        } else {
            Err("REDDEDİLDİ: kullanıcı fiziksel onay kartını onaylamadı (veya süre doldu); işlem yapılmadı.".into())
        }
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn Body) -> BodyResult<T> + Send + 'static,
    ) -> BodyResult<T> {
        let b = self.body.clone();
        tokio::task::spawn_blocking(move || f(b.as_ref()))
            .await
            .map_err(|e| e.to_string())?
    }

    #[tool(
        description = "List monitors and vision scope.",
        annotations(read_only_hint = true)
    )]
    async fn monitors(&self) -> Result<CallToolResult, McpError> {
        let s = vyra_core::settings::Settings::load();
        let panel = s.monitor_mode().to_string();
        let vision = s.vision_mode().to_string();
        Ok(match self.run(|b| b.monitors()).await {
            Ok(ms) => {
                let mut lines = vec![format!("Panel ekranı: {panel} | Görüş kapsamı: {vision}")];
                for m in ms {
                    let tag = if m.primary { " [ana]" } else { "" };
                    lines.push(format!(
                        "- {} ({}x{} @ {},{}){tag}",
                        m.name, m.width, m.height, m.x, m.y
                    ));
                }
                text(lines.join("\n"))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(
        description = "List open windows with title, monitor, geometry, focus.",
        annotations(read_only_hint = true)
    )]
    async fn windows(&self) -> Result<CallToolResult, McpError> {
        let wins = vyra_core::focus::read_windows();
        if wins.is_empty() {
            return Ok(text("(açık pencere bilgisi yok)"));
        }
        let lines: Vec<String> = wins
            .iter()
            .filter(|w| !w.class.to_lowercase().contains("vyra"))
            .map(|w| {
                let flags = match (w.active, w.minimized) {
                    (true, _) => " [odakta]",
                    (false, true) => " [küçültülmüş]",
                    _ => "",
                };
                format!(
                    "- {} \"{}\" | ekran: {} | ({},{},{},{}){flags}",
                    w.class, w.caption, w.output, w.x, w.y, w.w, w.h
                )
            })
            .collect();
        Ok(text(lines.join("\n")))
    }

    #[tool(description = "Bring a window to front and focus it.")]
    async fn focus_window(
        &self,
        Parameters(a): Parameters<FocusWindowArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "focus_window");
        let _g = act!(self);
        if self.repeated(format!("focus:{}", a.target)) {
            return Ok(fail(REPEAT_MSG));
        }
        Ok(
            match tokio::task::spawn_blocking(move || vyra_core::focus::activate_window(&a.target))
                .await
            {
                Ok(Ok(m)) => {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    self.saw();
                    let hint = app_shortcut_hint(&m);
                    text(format!("{m}{hint}"))
                }
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Window action: focus, close, minimize, maximize, move, tile_top, tile_bottom, tile_left, tile_right, tile_tl, tile_tr, tile_bl, tile_br."
    )]
    async fn window_action(
        &self,
        Parameters(a): Parameters<WindowActionArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "window_action");
        let _g = act!(self);
        if self.repeated(format!("window:{}:{}:{:?}", a.target, a.action, a.monitor)) {
            return Ok(fail(REPEAT_MSG));
        }
        Ok(
            match tokio::task::spawn_blocking(move || {
                vyra_core::focus::window_action(&a.target, &a.action, a.monitor.as_deref())
            })
            .await
            {
                Ok(Ok(m)) => {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    self.saw();
                    let hint = app_shortcut_hint(&m);
                    text(format!("{m}{hint}"))
                }
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(description = "Read/write clipboard (paste=true pastes with Ctrl+V).")]
    async fn clipboard(
        &self,
        Parameters(a): Parameters<ClipboardArgs>,
    ) -> Result<CallToolResult, McpError> {
        let do_paste = a.paste.unwrap_or(false);
        let action = a.action.trim().to_lowercase();
        if action == "write" || action == "set" {
            dry!(self, "clipboard");
            let _g = act!(self);
            let txt = a.text.unwrap_or_default();
            let copied = tokio::task::spawn_blocking(move || clipboard_write(&txt))
                .await
                .map_err(|e| e.to_string());
            if let Err(e) | Ok(Err(e)) = copied {
                return Ok(fail(e));
            }
            if do_paste {
                if let Err(e) = self.focus_ok() {
                    return Ok(fail(e));
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
                let paste_combo = if cfg!(target_os = "macos") {
                    "cmd+v"
                } else {
                    "ctrl+v"
                };
                return Ok(match self.run(move |b| b.key(paste_combo)).await {
                    Ok(()) => text("kopyalandı ve yapıştırıldı"),
                    Err(e) => fail(e),
                });
            }
            return Ok(text("panoya kopyalandı"));
        }
        Ok(
            match tokio::task::spawn_blocking(move || match action.as_str() {
                "read" | "get" => clipboard_read(),
                x => Err(format!("bilinmeyen pano işlemi: {x} (read veya write)")),
            })
            .await
            {
                Ok(Ok(m)) => text(m),
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Take coordinate-ruled screenshot (use only when needed; zoom_x/zoom_y for 1:1 crop).",
        annotations(read_only_hint = true)
    )]
    async fn screenshot(
        &self,
        Parameters(a): Parameters<ScreenshotArgs>,
    ) -> Result<CallToolResult, McpError> {
        let t_start = std::time::Instant::now();
        let _g = act!(self);
        use base64::Engine;
        // 1:1 doğal çözünürlük yakın çekim (zoom_x, zoom_y verilmişse)
        if let (Some(zx), Some(zy)) = (a.zoom_x, a.zoom_y) {
            let (zw, zh) = (480i32, 320i32);
            let region = ((zx - zw / 2).max(0), (zy - zh / 2).max(0), zw, zh);
            return Ok(match self.run(move |b| b.screenshot_crop(region)).await {
                Ok(s) => {
                    self.saw();
                    vyra_core::perf::record(
                        "screenshot_zoom",
                        t_start.elapsed().as_millis() as u64,
                        None,
                    );
                    let max_x = s.origin.0 + (s.width as f64 * s.scale).round() as i32;
                    let max_y = s.origin.1 + (s.height as f64 * s.scale).round() as i32;
                    CallToolResult::success(vec![
                        ContentBlock::text(format!(
                            "1:1 yakın çekim ({zx},{zy}); küresel aralık x={}..{}, y={}..{} (50 px artılar, 100 px etiketler)",
                            s.origin.0, max_x, s.origin.1, max_y
                        )),
                        ContentBlock::image(
                            base64::engine::general_purpose::STANDARD.encode(&s.jpeg),
                            "image/jpeg",
                        ),
                    ])
                }
                Err(e) => fail(e),
            });
        }
        let mon_arg = a.monitor.clone();
        let restricted =
            mon_arg.is_none() && vyra_core::settings::Settings::load().vision_mode() != "all";
        let all_ms = self.run(|b| b.monitors()).await.ok().unwrap_or_default();
        Ok(
            match self.run(move |b| b.screenshots(mon_arg.as_deref())).await {
                Ok(shots) => {
                    self.saw();
                    vyra_core::perf::record(
                        "screenshot",
                        t_start.elapsed().as_millis() as u64,
                        a.monitor.as_deref(),
                    );
                    // Gözlem kimliği (`since`): TÜM görüntünün tolerans payı olan parmak izi; ekranın herhangi bir
                    // yerindeki değişiklik (bildirim, odaksız pencere) görüntünün yeniden gönderilmesini sağlar.
                    // İlerleme koruması ise yalnız odaktaki pencerenin bölgesini izler: başka yerdeki video ya da
                    // canlı terminal eylemin etkisizliğini gizlemesin.
                    let active = vyra_core::focus::read_windows()
                        .into_iter()
                        .find(|w| w.active && !w.minimized);
                    let fps: Option<Vec<(u64, u64)>> = tokio::task::block_in_place(|| {
                        shots
                            .iter()
                            .map(|s| {
                                let rect = active.as_ref().and_then(|w| {
                                    vyra_body::shot::window_rect_in_shot(
                                        (w.x, w.y, w.w, w.h),
                                        s.origin,
                                        s.scale,
                                        (s.width, s.height),
                                    )
                                });
                                Some((
                                    vyra_body::shot::fingerprint(&s.jpeg)?,
                                    vyra_body::shot::fingerprint_in(&s.jpeg, rect)?,
                                ))
                            })
                            .collect()
                    });
                    let mix = |it: &mut dyn Iterator<Item = u64>| {
                        it.fold(0xcbf2_9ce4_8422_2325u64, |h, f| {
                            (h ^ f).wrapping_mul(0x0100_0000_01b3)
                        })
                    };
                    let obs = fps.as_ref().map(|v| {
                        let h = mix(&mut v.iter().map(|p| p.0));
                        format!("{h:016x}")
                    });
                    let stuck = fps.as_ref().is_some_and(|v| {
                        let region = mix(&mut v.iter().map(|p| p.1));
                        self.progress
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .observe(region)
                    });
                    if let (Some(id), Some(since)) = (&obs, a.since.as_deref()) {
                        if id == since && !stuck {
                            return Ok(text(format!("DEĞİŞMEDİ (gözlem {id}); ekran önceki görüntüyle aynı, görüntü yeniden gönderilmedi.")));
                        }
                    }
                    let mut blocks = Vec::with_capacity(shots.len() * 2 + 2);
                    if let Some(id) = &obs {
                        blocks.push(ContentBlock::text(format!("gözlem={id} (sonraki screenshot'ta since=\"{id}\" ver; değişmediyse görüntü gelmez)")));
                    }
                    if stuck {
                        blocks.push(ContentBlock::text(PROGRESS_MSG));
                    }
                    let shown: Vec<&str> =
                        shots.iter().filter_map(|s| s.monitor.as_deref()).collect();
                    let others: Vec<String> = all_ms
                        .iter()
                        .filter(|m| !shown.contains(&m.name.as_str()))
                        .map(|m| format!("{} ({}x{} @ {},{})", m.name, m.width, m.height, m.x, m.y))
                        .collect();
                    for s in &shots {
                        let mon_desc = match &s.monitor {
                            Some(name) => format!("monitör={name}"),
                            None => "monitör=tüm_ekranlar".into(),
                        };
                        let max_x = s.origin.0 + (s.width as f64 * s.scale).round() as i32;
                        let max_y = s.origin.1 + (s.height as f64 * s.scale).round() as i32;
                        blocks.push(ContentBlock::text(format!(
                        "{mon_desc}; geçerli küresel aralık x={}..{}, y={}..{} (veya monitor=\"{}\" + rx/ry=0..1000; görüntü {}x{}, scale={:.4})",
                        s.origin.0,
                        max_x,
                        s.origin.1,
                        max_y,
                        s.monitor.as_deref().unwrap_or("auto"),
                        s.width,
                        s.height,
                        s.scale
                    )));
                        blocks.push(ContentBlock::image(
                            base64::engine::general_purpose::STANDARD.encode(&s.jpeg),
                            "image/jpeg",
                        ));
                    }
                    if !restricted && !others.is_empty() {
                        blocks.push(ContentBlock::text(format!(
                            "diğer monitörler (yaklaşmak için monitor parametresi ver): {}",
                            others.join(", ")
                        )));
                    }
                    CallToolResult::success(blocks)
                }
                Err(e) => fail(e),
            },
        )
    }

    #[tool(
        description = "List registered code project folders.",
        annotations(read_only_hint = true)
    )]
    async fn projects(&self) -> Result<CallToolResult, McpError> {
        let s = vyra_core::settings::Settings::load();
        Ok(text(if s.projects.is_empty() {
            "Kayıtlı proje yok.".to_string()
        } else {
            s.projects
                .iter()
                .map(|p| format!("{} ({})", p.name, p.path))
                .collect::<Vec<_>>()
                .join("\n")
        }))
    }

    #[tool(description = "Run a coding task in a registered project.")]
    async fn code(&self, Parameters(a): Parameters<CodeArgs>) -> Result<CallToolResult, McpError> {
        dry!(self, "code");
        let s = vyra_core::settings::Settings::load();
        let pl = match code::plan(&s, &a.project, &a.task, a.level.as_deref()) {
            Ok(p) => p,
            Err(e) => return Ok(fail(e)),
        };
        let model = pl.model.clone();
        Ok(match code::run(pl).await {
            Ok(r) => text(format!("[{model}] {r}")),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Ask a higher-tier model one concise question when stuck.")]
    async fn consult(
        &self,
        Parameters(a): Parameters<ConsultArgs>,
    ) -> Result<CallToolResult, McpError> {
        let s = vyra_core::settings::Settings::load();
        let pl = match code::consult_plan(&s, a.level.as_deref().unwrap_or("medium"), &a.question) {
            Ok(p) => p,
            Err(e) => return Ok(fail(e)),
        };
        let model = pl.model.clone();
        Ok(match code::run(pl).await {
            Ok(r) => text(format!("[{model}] {r}")),
            Err(e) => fail(e),
        })
    }

    #[tool(
        description = "Kullanıcının sesle söylediği metni bekler. Metin varsa hemen, yoksa süre dolana kadar bekleyip döner. 'sessizlik' dönerse tekrar çağır."
    )]
    async fn listen(
        &self,
        Parameters(a): Parameters<ListenArgs>,
    ) -> Result<CallToolResult, McpError> {
        if let Some((port, token)) = self.gate.get() {
            let _ = ipc::publish(*port, token);
        }
        let secs = a.seconds.unwrap_or(45).min(600);
        Ok(text(
            self.inbox
                .listen(Duration::from_secs(secs))
                .await
                .unwrap_or_else(|| "sessizlik".into()),
        ))
    }

    #[tool(
        description = "Accessibility UI element tree with global coordinates.",
        annotations(read_only_hint = true)
    )]
    async fn snapshot(
        &self,
        Parameters(a): Parameters<SnapshotArgs>,
    ) -> Result<CallToolResult, McpError> {
        let t_start = std::time::Instant::now();
        let _g = act!(self);
        let max = a.max_nodes.unwrap_or(150) as usize;
        let app_q = a.app.clone();
        let query = a.query.clone();
        let query_check = query.clone();
        Ok(
            match self
                .run(move |b| b.snapshot(app_q.as_deref(), query.as_deref(), max))
                .await
                .inspect(|_| {
                    self.saw();
                    vyra_core::perf::record("snapshot", t_start.elapsed().as_millis() as u64, None);
                }) {
                Ok(nodes) if nodes.is_empty() => {
                    #[cfg(target_os = "linux")]
                    let apps = vyra_body::a11y::list_apps().await.unwrap_or_default();
                    #[cfg(not(target_os = "linux"))]
                    let apps: Vec<String> = vec![];
                    if apps.is_empty() {
                        text("(öğe bulunamadı)")
                    } else {
                        text(format!(
                            "(öğe bulunamadı — açık erişilebilirlik uygulamaları: {})",
                            apps.join(", ")
                        ))
                    }
                }
                Ok(nodes) => {
                    let body_txt = nodes
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join("\n");
                    #[cfg(target_os = "linux")]
                    if let Some(q) = query_check
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let qf = vyra_core::launch::fold(q);
                        let qtoks = vyra_body::a11y::query_tokens(q);
                        let any_hit = nodes.iter().any(|n| {
                            vyra_body::a11y::query_matches(&n.name, n.text.as_deref(), &qf, &qtoks)
                        });
                        if !any_hit {
                            return Ok(text(format!(
                                "(doğrudan \"{q}\" eşleşmesi yok — bu penceredeki görünür kontroller; önce bunlarla gez):\n{body_txt}"
                            )));
                        }
                    }
                    #[cfg(not(target_os = "linux"))]
                    let _ = query_check;
                    text(body_txt)
                }
                Err(e) => fail(e),
            },
        )
    }

    #[tool(
        description = "Click id, (monitor+rx/ry), or (x,y); pass app guard to prevent misclicks."
    )]
    async fn click(
        &self,
        Parameters(a): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "click");
        let _g = act!(self);
        if self.repeated(format!(
            "click:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}",
            a.id, a.x, a.y, a.monitor, a.rx, a.ry, a.button
        )) {
            return Ok(fail(REPEAT_MSG));
        }
        self.progress_act();
        let prev_focus = vyra_core::focus::read().map(|f| f.id);
        let (target, clicked_xy) = if let Some(id) = a.id {
            (Target::Id(id), None)
        } else {
            let ms = self.run(|b| b.monitors()).await.ok().unwrap_or_default();
            let (gx, gy) = match resolve_xy(&ms, a.monitor.as_deref(), a.rx, a.ry, a.x, a.y) {
                Ok(p) => p,
                Err(e) => return Ok(fail(e)),
            };
            let wins = vyra_core::focus::read_windows();
            if let Err(e) = guard_click_point(gx, gy, a.app.as_deref(), &wins) {
                return Ok(fail(e));
            }
            let seen_id = self.seen.lock_safe().clone();
            let cur_f = vyra_core::focus::read();
            if let Err(e) = guard_stale_click(
                gx,
                gy,
                a.app.as_deref(),
                seen_id.as_deref(),
                cur_f.as_ref(),
                &wins,
            ) {
                return Ok(fail(e));
            }
            (Target::Xy(gx, gy), Some((gx, gy)))
        };
        let button = match a.button.as_deref().unwrap_or("left") {
            "left" => Button::Left,
            "right" => Button::Right,
            "double" => Button::Double,
            b => return Ok(fail(format!("bilinmeyen düğme: {b}"))),
        };
        Ok(match self.run(move |b| b.click(target, button)).await {
            Ok(()) => {
                let settle = match vyra_core::settings::Settings::load().speed_mode() {
                    "deliberate" => 90,
                    "balanced" => 60,
                    _ => 45,
                };
                tokio::time::sleep(Duration::from_millis(settle)).await;
                self.saw();
                let xy_tag = clicked_xy
                    .map(|(x, y)| format!(" @ ({x},{y})"))
                    .unwrap_or_default();
                let cur = vyra_core::focus::read()
                    .map(|f| {
                        let chg = if prev_focus.as_deref() != Some(f.id.as_str()) {
                            "odak değişti → "
                        } else {
                            "odak: "
                        };
                        format!(
                            " ({chg}{} \"{}\", {})",
                            f.class,
                            f.caption.chars().take(35).collect::<String>(),
                            f.output
                        )
                    })
                    .unwrap_or_default();
                text(format!("tamam{xy_tag}{cur}"))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Move pointer without clicking.")]
    async fn hover(
        &self,
        Parameters(a): Parameters<HoverArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "hover");
        let _g = act!(self);
        let target = if let Some(id) = a.id {
            Target::Id(id)
        } else {
            let ms = self.run(|b| b.monitors()).await.ok().unwrap_or_default();
            match resolve_xy(&ms, a.monitor.as_deref(), a.rx, a.ry, a.x, a.y) {
                Ok((gx, gy)) => Target::Xy(gx, gy),
                Err(e) => return Ok(fail(e)),
            }
        };
        Ok(match self.run(move |b| b.hover(target)).await {
            Ok(()) => text("tamam"),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Left-button drag between two global coordinates.")]
    async fn drag(&self, Parameters(a): Parameters<DragArgs>) -> Result<CallToolResult, McpError> {
        dry!(self, "drag");
        let _g = act!(self);
        self.progress_act();
        Ok(
            match self
                .run(move |b| b.drag((a.from_x, a.from_y), (a.to_x, a.to_y)))
                .await
            {
                Ok(()) => {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    self.saw();
                    text("tamam")
                }
                Err(e) => fail(e),
            },
        )
    }

    #[tool(description = "Type into focused field (app guard, optional clear and enter).")]
    async fn type_text(
        &self,
        Parameters(a): Parameters<TypeArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "type_text");
        if let Some(cur) = vyra_core::focus::read() {
            if let Some((kind, detail)) =
                vyra_core::confirm::classify_typed_text(&a.text, &cur.class, &cur.caption)
            {
                if let Err(e) = self.gate_destructive(kind, &detail).await {
                    return Ok(fail(e));
                }
            }
        }
        let _g = act!(self);
        if self.repeated(format!("type:{}:{:?}", a.text, a.clear)) {
            return Ok(fail(REPEAT_MSG));
        }
        self.progress_act();
        if let Some(want) = a.app.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(cur) = vyra_core::focus::read() {
                if !focus_matches_app(want, &cur) {
                    return Ok(fail(format!(
                        "REDDEDİLDİ (yanlış pencere koruması): Odakta \"{want}\" değil, {} \"{}\" ({}) var; tek harf yazılmadı. Önce `focus_window(\"{want}\")` veya hedef kutuya `click` yap.",
                        cur.class,
                        cur.caption.chars().take(40).collect::<String>(),
                        cur.output
                    )));
                }
            }
        }
        if a.clear.unwrap_or(false) {
            if let Err(e) = self.focus_ok() {
                return Ok(fail(e));
            }
            if let Err(e) = self.run(|b| b.key("ctrl+a")).await {
                return Ok(fail(e));
            }
            if let Err(e) = self.run(|b| b.key("Backspace")).await {
                return Ok(fail(e));
            }
        }
        let chars: Vec<char> = a.text.chars().collect();
        for (i, part) in chars.chunks(8).enumerate() {
            if let Err(e) = self.focus_ok() {
                let done = i * 8;
                return Ok(fail(if done == 0 {
                    e
                } else {
                    format!("{done} karakter yazıldı, sonra durdum. {e}")
                }));
            }
            if vyra_core::cursor_fx::yielded_since(_g.started) {
                return Ok(fail(format!(
                    "{} karakter yazıldı, sonra durdum. {STOPPED_MSG}",
                    i * 8
                )));
            }
            let part: String = part.iter().collect();
            if let Err(e) = self.run(move |b| b.type_text(&part)).await {
                return Ok(fail(e));
            }
        }
        if a.enter.unwrap_or(false) {
            if let Err(e) = self.focus_ok() {
                return Ok(fail(e));
            }
            if let Err(e) = self.run(|b| b.key("Enter")).await {
                return Ok(fail(e));
            }
        }
        let cur = vyra_core::focus::read()
            .map(|f| {
                format!(
                    " (odak: {} \"{}\")",
                    f.class,
                    f.caption.chars().take(35).collect::<String>()
                )
            })
            .unwrap_or_default();
        Ok(text(format!("tamam{cur}")))
    }

    #[tool(description = "Press key/shortcut and return updated focused window/tab title.")]
    async fn key(&self, Parameters(a): Parameters<KeyArgs>) -> Result<CallToolResult, McpError> {
        dry!(self, "key");
        if is_blocked_key(&a.combo) {
            return Ok(fail(format!(
                "REDDEDİLDİ: \"{}\" sistem kilitleme/oturum kapatma kısayolu engellendi.",
                a.combo
            )));
        }
        if let Some((kind, detail)) = vyra_core::confirm::classify_key(&a.combo) {
            if let Err(e) = self.gate_destructive(kind, &detail).await {
                return Ok(fail(e));
            }
        }
        let _g = act!(self);
        if let Err(e) = self.focus_ok() {
            return Ok(fail(e));
        }
        self.progress_act();
        let combo_low = a.combo.to_lowercase();
        let may_switch_tab = combo_low.contains("tab")
            || combo_low == "ctrl+w"
            || combo_low == "ctrl+shift+t"
            || combo_low == "ctrl+t"
            || (combo_low.starts_with("ctrl+") && combo_low.len() == 6);
        let prev_cap = vyra_core::focus::read().map(|f| f.caption);
        Ok(match self.run(move |b| b.key(&a.combo)).await {
            Ok(()) => {
                // Sekme/pencere değiştiren kısayolda KWin başlığı güncellensin, ek screenshot gerekmesin!
                let wait_ms = if may_switch_tab { 130 } else { 50 };
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                self.saw();
                let cur = vyra_core::focus::read()
                    .map(|f| {
                        let chg = if prev_cap.as_deref() != Some(f.caption.as_str()) {
                            "yeni odak: "
                        } else {
                            "odak: "
                        };
                        format!(
                            " ({chg}{} \"{}\", {})",
                            f.class,
                            f.caption.chars().take(65).collect::<String>(),
                            f.output
                        )
                    })
                    .unwrap_or_default();
                text(format!("tamam{cur}"))
            }
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Scroll wheel (up/down/left/right).")]
    async fn scroll(
        &self,
        Parameters(a): Parameters<ScrollArgs>,
    ) -> Result<CallToolResult, McpError> {
        dry!(self, "scroll");
        let _g = act!(self);
        let dir = match a.direction.as_str() {
            "up" => Dir::Up,
            "down" => Dir::Down,
            "left" => Dir::Left,
            "right" => Dir::Right,
            d => return Ok(fail(format!("bilinmeyen yön: {d}"))),
        };
        let n = a.amount.unwrap_or(3);
        Ok(match self.run(move |b| b.scroll(dir, n)).await {
            Ok(()) => text("tamam"),
            Err(e) => fail(e),
        })
    }

    #[tool(description = "Open app, URL, URI, or file/folder; focuses if already running.")]
    async fn open(&self, Parameters(a): Parameters<OpenArgs>) -> Result<CallToolResult, McpError> {
        dry!(self, "open");
        let _g = act!(self);
        if self.repeated(format!("open:{}:{:?}", a.target, a.app)) {
            return Ok(fail(REPEAT_MSG));
        }
        Ok(
            match tokio::task::spawn_blocking(move || {
                vyra_core::launch::open_with(&a.target, a.app.as_deref())
            })
            .await
            {
                Ok(Ok(m)) => {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    self.saw();
                    let hint = app_shortcut_hint(&m);
                    text(format!("{m}{hint}"))
                }
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Media & volume control (verifies MPRIS title; for focused web media tab use key('k'))."
    )]
    async fn media(
        &self,
        Parameters(a): Parameters<MediaArgs>,
    ) -> Result<CallToolResult, McpError> {
        let act = a.action.trim().to_lowercase();
        if dry_mutates("media", &act) {
            dry!(self, &format!("media {act}"));
        }
        if matches!(act.as_str(), "volume_set" | "set_volume") {
            if let Some(p) = a.percent.filter(|&p| p > 100) {
                return Ok(fail(format!(
                    "Geçersiz ses düzeyi: %{p} (izin verilen aralık 0–100). Sesi %100'e ÇIKARMA ve değiştirme; kullanıcıya sesin en fazla %100 olabileceğini ve konuşmada örn. \"%25\" gibi başka bir değer mi demek istediğini kısaca sor."
                )));
            }
        }
        let Some(m) = vyra_core::media::Media::parse(&a.action, a.percent) else {
            return Ok(fail(format!(
                "bilinmeyen işlem veya eksik yüzde: {} (volume_set için percent=0..100 gerekir)",
                a.action
            )));
        };
        let app = a.app.clone();
        Ok(
            match tokio::task::spawn_blocking(move || {
                vyra_core::media::run_with_app(m, vyra_core::media::Target::Any, app.as_deref())
            })
            .await
            {
                Ok(Ok(msg)) => text(msg),
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(description = "Short sleep (max 3000 ms).")]
    async fn wait(&self, Parameters(a): Parameters<WaitArgs>) -> Result<CallToolResult, McpError> {
        tokio::time::sleep(Duration::from_millis(a.ms.min(3_000))).await;
        Ok(text("tamam"))
    }

    #[tool(
        description = "OS control: info, list_apps, find_file, kill_app, brightness, sleep, lock, shutdown/reboot (shutdown/reboot only open a confirmation card for the user; you cannot confirm, and input tools are paused until the user decides)."
    )]
    async fn system(
        &self,
        Parameters(a): Parameters<SystemArgs>,
    ) -> Result<CallToolResult, McpError> {
        let act = a.action.trim().to_lowercase();
        if dry_mutates("system", &act) {
            dry!(self, &format!("system {act}"));
        }
        Ok(
            match tokio::task::spawn_blocking(move || match act.as_str() {
                "info" | "status" => Ok(vyra_core::sysops::system_info()),
                "list_apps" | "apps" | "dock" => {
                    let q = if act == "dock" && a.query.is_none() {
                        Some("dock".to_string())
                    } else {
                        a.query
                    };
                    Ok(vyra_core::sysops::list_apps(q.as_deref()))
                }
                "find_file" | "find" => {
                    vyra_core::sysops::find_file(a.query.as_deref().unwrap_or(""), a.dir.as_deref())
                }
                "kill_app" | "kill" | "close_app" => {
                    vyra_core::sysops::kill_app(a.query.as_deref().unwrap_or(""))
                }
                "brightness" => vyra_core::sysops::brightness(a.percent.unwrap_or(70)),
                "shutdown" | "poweroff" | "reboot" | "restart" | "sleep" | "suspend" | "lock" => {
                    vyra_core::sysops::power(&act)
                }
                other => Err(format!(
                    "bilinmeyen sistem işlemi: {other} (info, list_apps, find_file, kill_app, brightness, sleep, lock, shutdown, reboot)"
                )),
            })
            .await
            {
                Ok(Ok(m)) => text(m),
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Local persistent memory: list, remember, remember_procedure, add_vocab, forget (no secrets)."
    )]
    async fn memory(
        &self,
        Parameters(a): Parameters<MemoryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let act = a.action.trim().to_lowercase();
        if dry_mutates("memory", &act) {
            dry!(self, &format!("memory {act}"));
        }
        Ok(
            match tokio::task::spawn_blocking(move || {
                let mut mem = vyra_core::memory::Memory::load();
                let res = match act.as_str() {
                    "list" | "search" | "get" => {
                        return Ok(mem.format_list(a.key.as_deref().or(a.value.as_deref())));
                    }
                    "remember" | "save" | "set" => mem.remember_fact(
                        a.kind.as_deref().unwrap_or("fact"),
                        a.key.as_deref().unwrap_or(""),
                        a.value.as_deref().unwrap_or(""),
                    )?,
                    "remember_procedure" | "procedure" => mem.remember_procedure(
                        a.kind.as_deref().unwrap_or(""),
                        a.key.as_deref().unwrap_or(""),
                        a.value.as_deref().unwrap_or(""),
                    )?,
                    "add_vocab" | "vocab" => {
                        let raw = a.value.as_deref().or(a.key.as_deref()).unwrap_or("");
                        let n = mem.add_vocab_terms(&[raw]);
                        format!("{n} terim ses sözlüğüne eklendi")
                    }
                    "forget" | "delete" | "remove" => {
                        let q = a.key.as_deref().or(a.value.as_deref()).unwrap_or("");
                        let n = mem.forget(q);
                        format!("{n} hafıza kaydı silindi")
                    }
                    other => {
                        return Err(format!(
                            "bilinmeyen hafıza işlemi: {other} (list, remember, remember_procedure, add_vocab, forget)"
                        ));
                    }
                };
                mem.save()?;
                vyra_core::machine::invalidate_cache();
                Ok(res)
            })
            .await
            {
                Ok(Ok(m)) => text(m),
                Ok(Err(e)) => fail(e),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Execute 1..=8 sequential desktop steps in ONE turn (focus_window, open, click, hover, type_text, key, scroll, wait, clipboard_write) with full safety guards; cuts multi-step latency by 2-4x."
    )]
    async fn act_batch(
        &self,
        Parameters(a): Parameters<ActBatchArgs>,
    ) -> Result<CallToolResult, McpError> {
        if a.steps.is_empty() {
            return Ok(fail("act_batch: en az 1 adım ver."));
        }
        if a.steps.len() > 8 {
            return Ok(fail(format!(
                "act_batch: tek çağrıda en fazla 8 adım desteklenir (verilen: {}).",
                a.steps.len()
            )));
        }
        // Ön doğrulama: blok içinde engelli tuş veya bilinmeyen işlem varsa tek bir adım bile çalışmadan reddet.
        let mut destructive: Option<(&'static str, String)> = None;
        let cur_focus = vyra_core::focus::read();
        for (idx, st) in a.steps.iter().enumerate() {
            let act_name = st.action.trim().to_lowercase();
            match act_name.as_str() {
                "focus_window" | "window_action" | "open" | "click" | "hover" | "type_text"
                | "key" | "scroll" | "wait" | "clipboard_write" => {}
                other => {
                    return Ok(fail(format!(
                        "act_batch adım {}: bilinmeyen işlem \"{other}\" (focus_window, window_action, open, click, hover, type_text, key, scroll, wait, clipboard_write)",
                        idx + 1
                    )));
                }
            }
            if act_name == "key" {
                let combo = st.combo.as_deref().unwrap_or("").trim();
                if combo.is_empty() {
                    return Ok(fail(format!("act_batch adım {}: combo boş.", idx + 1)));
                }
                if is_blocked_key(combo) {
                    return Ok(fail(format!(
                        "REDDEDİLDİ (adım {}): \"{combo}\" sistem kilitleme/oturum kapatma kısayolu engellendi.",
                        idx + 1
                    )));
                }
                if destructive.is_none() {
                    destructive = vyra_core::confirm::classify_key(combo);
                }
            } else if act_name == "type_text" && destructive.is_none() {
                let txt = st.text.as_deref().unwrap_or("");
                let (fc, fcap) = cur_focus
                    .as_ref()
                    .map(|f| (f.class.as_str(), f.caption.as_str()))
                    .unwrap_or(("", ""));
                let tgt_hint = st.app.as_deref().or(st.target.as_deref()).unwrap_or("");
                destructive = vyra_core::confirm::classify_typed_text(txt, fc, fcap)
                    .or_else(|| vyra_core::confirm::classify_typed_text(txt, tgt_hint, ""));
            }
        }
        dry!(self, &format!("act_batch ({} adım)", a.steps.len()));
        if let Some((kind, detail)) = destructive {
            if let Err(e) = self.gate_destructive(kind, &detail).await {
                return Ok(fail(e));
            }
        }
        let t_start = std::time::Instant::now();
        let _g = act!(self);
        let total = a.steps.len();
        let mut done_tags: Vec<String> = Vec::with_capacity(total);

        for (idx, st) in a.steps.into_iter().enumerate() {
            let n = idx + 1;
            if vyra_core::cursor_fx::yielded_since(_g.started) {
                return Ok(fail(format!(
                    "act_batch adım {n}/{total} öncesi durduruldu ({STOPPED_MSG}) | tamamlanan: [{}]",
                    done_tags.join(", ")
                )));
            }
            if vyra_core::confirm::pending().is_some() {
                return Ok(fail(format!(
                    "act_batch adım {n}/{total} öncesi durduruldu ({}) | tamamlanan: [{}]",
                    vyra_core::confirm::INPUT_BLOCKED,
                    done_tags.join(", ")
                )));
            }
            let act_name = st.action.trim().to_lowercase();
            let step_res: Result<(), String> = match act_name.as_str() {
                "focus_window" => {
                    let tgt = st
                        .target
                        .or(st.app)
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| "target gerekli".to_string());
                    match tgt {
                        Ok(t) => match tokio::task::spawn_blocking(move || {
                            vyra_core::focus::activate_window(&t)
                        })
                        .await
                        {
                            Ok(Ok(_)) => {
                                tokio::time::sleep(Duration::from_millis(60)).await;
                                self.saw();
                                Ok(())
                            }
                            Ok(Err(e)) => Err(e),
                            Err(e) => Err(e.to_string()),
                        },
                        Err(e) => Err(e),
                    }
                }
                "window_action" => {
                    let tgt = st
                        .target
                        .or(st.app)
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| "target gerekli".to_string());
                    let op = st
                        .op
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "focus".into());
                    let mon = st.monitor;
                    match tgt {
                        Ok(t) => match tokio::task::spawn_blocking(move || {
                            vyra_core::focus::window_action(&t, &op, mon.as_deref())
                        })
                        .await
                        {
                            Ok(Ok(_)) => {
                                tokio::time::sleep(Duration::from_millis(60)).await;
                                self.saw();
                                Ok(())
                            }
                            Ok(Err(e)) => Err(e),
                            Err(e) => Err(e.to_string()),
                        },
                        Err(e) => Err(e),
                    }
                }
                "open" => {
                    let tgt = st
                        .target
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| "target gerekli".to_string());
                    let app = st.app;
                    match tgt {
                        Ok(t) => match tokio::task::spawn_blocking(move || {
                            vyra_core::launch::open_with(&t, app.as_deref())
                        })
                        .await
                        {
                            Ok(Ok(_)) => {
                                tokio::time::sleep(Duration::from_millis(120)).await;
                                self.saw();
                                Ok(())
                            }
                            Ok(Err(e)) => Err(e),
                            Err(e) => Err(e.to_string()),
                        },
                        Err(e) => Err(e),
                    }
                }
                "click" => {
                    self.progress_act();
                    let expected_app = st.app.or(st.target);
                    let target = if let Some(id) = st.id {
                        Ok(Target::Id(id))
                    } else {
                        let ms = self.run(|b| b.monitors()).await.ok().unwrap_or_default();
                        match resolve_xy(&ms, st.monitor.as_deref(), st.rx, st.ry, st.x, st.y) {
                            Ok((gx, gy)) => {
                                let wins = vyra_core::focus::read_windows();
                                guard_click_point(gx, gy, expected_app.as_deref(), &wins)
                                    .map(|()| Target::Xy(gx, gy))
                            }
                            Err(e) => Err(e),
                        }
                    };
                    let button = match st.button.as_deref().unwrap_or("left") {
                        "left" => Ok(Button::Left),
                        "right" => Ok(Button::Right),
                        "double" => Ok(Button::Double),
                        b => Err(format!("bilinmeyen düğme: {b}")),
                    };
                    match (target, button) {
                        (Ok(t), Ok(b)) => match self.run(move |body| body.click(t, b)).await {
                            Ok(()) => {
                                let settle =
                                    match vyra_core::settings::Settings::load().speed_mode() {
                                        "deliberate" => 85,
                                        "balanced" => 55,
                                        _ => 40,
                                    };
                                tokio::time::sleep(Duration::from_millis(settle)).await;
                                self.saw();
                                Ok(())
                            }
                            Err(e) => Err(e),
                        },
                        (Err(e), _) | (_, Err(e)) => Err(e),
                    }
                }
                "hover" => {
                    let target = if let Some(id) = st.id {
                        Ok(Target::Id(id))
                    } else {
                        let ms = self.run(|b| b.monitors()).await.ok().unwrap_or_default();
                        resolve_xy(&ms, st.monitor.as_deref(), st.rx, st.ry, st.x, st.y)
                            .map(|(gx, gy)| Target::Xy(gx, gy))
                    };
                    match target {
                        Ok(t) => self.run(move |body| body.hover(t)).await,
                        Err(e) => Err(e),
                    }
                }
                "type_text" => {
                    self.progress_act();
                    let expected_app = st.app.or(st.target);
                    let txt = st.text.unwrap_or_default();
                    let mut res = Ok(());
                    if let Some(want) = expected_app
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        if let Some(cur) = vyra_core::focus::read() {
                            if !focus_matches_app(want, &cur) {
                                res = Err(format!(
                                    "REDDEDİLDİ (yanlış pencere): odakta \"{want}\" değil, {} \"{}\" var",
                                    cur.class,
                                    cur.caption.chars().take(40).collect::<String>()
                                ));
                            }
                        }
                    }
                    if res.is_ok() && st.clear.unwrap_or(false) {
                        res = self.focus_ok();
                        if res.is_ok() {
                            res = self.run(|b| b.key("ctrl+a")).await;
                        }
                        if res.is_ok() {
                            res = self.run(|b| b.key("Backspace")).await;
                        }
                    }
                    if res.is_ok() {
                        let chars: Vec<char> = txt.chars().collect();
                        for part in chars.chunks(8) {
                            if let Err(e) = self.focus_ok() {
                                res = Err(e);
                                break;
                            }
                            if vyra_core::cursor_fx::yielded_since(_g.started) {
                                res = Err(STOPPED_MSG.into());
                                break;
                            }
                            let chunk: String = part.iter().collect();
                            if let Err(e) = self.run(move |b| b.type_text(&chunk)).await {
                                res = Err(e);
                                break;
                            }
                        }
                    }
                    if res.is_ok() && st.enter.unwrap_or(false) {
                        res = self.focus_ok();
                        if res.is_ok() {
                            res = self.run(|b| b.key("Enter")).await;
                        }
                    }
                    res
                }
                "key" => {
                    let combo = st.combo.unwrap_or_default();
                    if let Err(e) = self.focus_ok() {
                        Err(e)
                    } else {
                        self.progress_act();
                        let c2 = combo.clone();
                        match self.run(move |b| b.key(&c2)).await {
                            Ok(()) => {
                                tokio::time::sleep(Duration::from_millis(55)).await;
                                self.saw();
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                }
                "scroll" => {
                    let dir = match st.direction.as_deref().unwrap_or("down") {
                        "up" => Ok(Dir::Up),
                        "down" => Ok(Dir::Down),
                        "left" => Ok(Dir::Left),
                        "right" => Ok(Dir::Right),
                        d => Err(format!("bilinmeyen yön: {d}")),
                    };
                    let amt = st.amount.unwrap_or(3);
                    match dir {
                        Ok(d) => self.run(move |b| b.scroll(d, amt)).await,
                        Err(e) => Err(e),
                    }
                }
                "wait" => {
                    let ms = st.ms.unwrap_or(150).min(2_000);
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    Ok(())
                }
                "clipboard_write" => {
                    let txt = st.text.unwrap_or_default();
                    let copied = tokio::task::spawn_blocking(move || clipboard_write(&txt))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r);
                    match copied {
                        Ok(()) if st.paste.unwrap_or(false) => {
                            if let Err(e) = self.focus_ok() {
                                Err(e)
                            } else {
                                tokio::time::sleep(Duration::from_millis(25)).await;
                                let combo = if cfg!(target_os = "macos") {
                                    "cmd+v"
                                } else {
                                    "ctrl+v"
                                };
                                self.run(move |b| b.key(combo)).await
                            }
                        }
                        Ok(()) => Ok(()),
                        Err(e) => Err(e),
                    }
                }
                other => Err(format!("bilinmeyen işlem: {other}")),
            };
            match step_res {
                Ok(()) => done_tags.push(format!("{n}:{act_name}")),
                Err(e) => {
                    let ms = t_start.elapsed().as_millis() as u64;
                    vyra_core::perf::record("act_batch_err", ms, Some(&format!("{n}/{total}")));
                    return Ok(fail(format!(
                        "act_batch adım {n}/{total} ({act_name}) başarısız: {e} | tamamlanan: [{}]",
                        done_tags.join(", ")
                    )));
                }
            }
        }
        let ms = t_start.elapsed().as_millis() as u64;
        vyra_core::perf::record("act_batch", ms, Some(&format!("{total}x")));
        let cur = vyra_core::focus::read()
            .map(|f| {
                format!(
                    " | odak: {} \"{}\" ({})",
                    f.class,
                    f.caption.chars().take(55).collect::<String>(),
                    f.output
                )
            })
            .unwrap_or_default();
        Ok(text(format!(
            "tamam ({total}/{total} adım, {ms} ms: {}){cur}",
            done_tags.join(" → ")
        )))
    }

    #[tool(
        description = "Check if the running Vyra desktop app is online, which AI it uses, and whether it is idle or busy.",
        annotations(read_only_hint = true)
    )]
    async fn vyra_status(&self) -> Result<CallToolResult, McpError> {
        let perf_line = vyra_core::perf::format_summary();
        let perf_suffix = if perf_line.is_empty() {
            String::new()
        } else {
            format!("\nGecikme özeti: {perf_line}")
        };
        Ok(
            match tokio::task::spawn_blocking(vyra_core::control::status).await {
                Ok(Ok(r)) => {
                    let client = r.client.as_deref().unwrap_or("yok");
                    let state = if r.busy == Some(true) {
                        "meşgul"
                    } else {
                        "hazır"
                    };
                    let pid = r
                        .pid
                        .map(|p| p.to_string())
                        .unwrap_or_else(|| "?".into());
                    let ver = r.version.as_deref().unwrap_or("?");
                    text(format!(
                        "Vyra uygulaması çalışıyor (v{ver}, pid={pid}, durum={state}, uygulama içi AI={client}). Doğrudan vyra masaüstü araçları ve vyra_delegate herhangi bir AI istemcisinden kullanılabilir.{perf_suffix}"
                    ))
                }
                Ok(Err(vyra_core::control::ControlError::NotRunning)) => text(format!(
                    "Vyra uygulaması şu an çalışmıyor (vyra_delegate kapalı), ancak doğrudan vyra MCP masaüstü araçları (open, windows, snapshot, click, type_text, key, screenshot, media, system, act_batch) kullanılabilir.{perf_suffix}"
                )),
                Ok(Err(e)) => fail(format!("Vyra durum kontrolü başarısız: {e}")),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Delegate a high-level manual/desktop task to the running Vyra app (uses Vyra's fast-path, pill UI, history, and background agent). Works from any AI regardless of which AI is selected in Vyra App."
    )]
    async fn vyra_delegate(
        &self,
        Parameters(a): Parameters<DelegateArgs>,
    ) -> Result<CallToolResult, McpError> {
        if self.internal {
            return Ok(fail(
                "REDDEDİLDİ: Zaten Vyra iç oturumundasın; öz-yinelemeyi önlemek için bu görevi doğrudan masaüstü araçlarıyla kendin yap.",
            ));
        }
        dry!(self, "vyra_delegate");
        let task = a.task.trim().to_string();
        if task.is_empty() {
            return Ok(fail("Boş görev gönderilemez."));
        }
        if vyra_core::confirm::pending().is_some() {
            return Ok(fail(vyra_core::confirm::INPUT_BLOCKED));
        }
        // ÖNEMLİ: burada `act!` (runtime.lock) ALINMAZ; vyra-app'in iç vyra-mcp süreci masaüstü kilidini alabilmelidir.
        let source = a.source.clone();
        let wait = a.wait.unwrap_or(true);
        let timeout_secs = a.timeout_secs.unwrap_or(180).clamp(5, 600);
        Ok(
            match tokio::task::spawn_blocking(move || {
                vyra_core::control::dispatch(task, source, wait, timeout_secs)
            })
            .await
            {
                Ok(Ok(r)) => {
                    let via = r.via.as_deref().unwrap_or(&r.status);
                    let msg = if r.reply.is_empty() {
                        format!("[vyra:{via}] {}", r.status)
                    } else {
                        format!("[vyra:{via}] {}", r.reply)
                    };
                    if r.ok {
                        text(msg)
                    } else {
                        fail(msg)
                    }
                }
                Ok(Err(vyra_core::control::ControlError::NotRunning)) => fail(
                    "Vyra uygulaması şu an çalışmıyor; bu işi doğrudan vyra MCP masaüstü araçlarıyla (open, windows, snapshot, click, type_text, key, screenshot, media, system) kendin yapabilirsin.",
                ),
                Ok(Err(e)) => fail(format!("Vyra'ya iletilemedi: {e}")),
                Err(e) => fail(e.to_string()),
            },
        )
    }

    #[tool(
        description = "Immediately stop whatever task the running Vyra app is currently executing."
    )]
    async fn vyra_stop(&self) -> Result<CallToolResult, McpError> {
        if self.internal {
            return Ok(fail(
                "REDDEDİLDİ: İç oturum kendi kendini vyra_stop ile durduramaz.",
            ));
        }
        dry!(self, "vyra_stop");
        vyra_core::cursor_fx::trigger_yield();
        Ok(
            match tokio::task::spawn_blocking(vyra_core::control::stop).await {
                Ok(Ok(r)) => text(r.reply),
                Ok(Err(vyra_core::control::ControlError::NotRunning)) => {
                    text("Vyra uygulaması çalışmıyor; aktif masaüstü eylemlerine durdurma işareti gönderildi.")
                }
                Ok(Err(e)) => fail(format!("Vyra durdurulamadı: {e}")),
                Err(e) => fail(e.to_string()),
            },
        )
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Vyra {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(INSTRUCTIONS)
    }
}

/// Jetonlu söz kapısı: ilk satır jeton olmalı, sonrakiler söylenen metin.
async fn serve_ipc(
    inbox: Arc<Inbox>,
    gate: Arc<std::sync::OnceLock<(u16, String)>>,
) -> std::io::Result<()> {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let token = ipc::new_token();
    let _ = gate.set((l.local_addr()?.port(), token.clone()));
    loop {
        let (s, _) = l.accept().await?;
        let (inbox, token) = (inbox.clone(), token.clone());
        tokio::spawn(async move {
            let mut lines = BufReader::new(s).lines();
            if lines.next_line().await.ok().flatten().as_deref() != Some(token.as_str()) {
                return;
            }
            while let Ok(Some(line)) = lines.next_line().await {
                if !line.trim().is_empty() {
                    inbox.push(line);
                }
            }
        });
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // `vyra-mcp doctor [--json]`: sunucu başlatmadan salt okunur kurulum denetimi.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("doctor") {
        let checks = vyra_core::doctor::run(&vyra_core::ipc::data_dir());
        if args.iter().any(|a| a == "--json") {
            println!(
                "{}",
                serde_json::json!({"ok": checks.iter().all(|c| c.ok), "checks": checks})
            );
        } else {
            println!("{}", vyra_core::doctor::render(&checks));
        }
        std::process::exit(i32::from(!checks.iter().all(|c| c.ok)));
    }
    if matches!(
        args.first().map(String::as_str),
        Some("connect" | "disconnect")
    ) {
        std::process::exit(connect::run(&args));
    }
    if let Some(code) = run_control_cli(&args) {
        std::process::exit(code);
    }
    vyra_core::ipc::secure_data_dir();
    let inbox = Arc::new(Inbox::default());
    let gate = Arc::new(std::sync::OnceLock::new());
    let (i, g) = (inbox.clone(), gate.clone());
    tokio::spawn(async move {
        if let Err(e) = serve_ipc(i, g).await {
            eprintln!("söz kapısı açılamadı: {e}");
        }
    });
    let (body, why) = vyra_body::default_body();
    if let Some(w) = why {
        eprintln!("beden kurulamadı: {w}");
    }
    let dry = args.iter().any(|a| a == "--dry-run") || std::env::var_os("VYRA_DRY_RUN").is_some();
    let internal =
        args.iter().any(|a| a == "--internal") || std::env::var_os("VYRA_INTERNAL").is_some();
    if dry {
        eprintln!("[vyra] KURU ÇALIŞTIRMA: yan etkili araçlar hiçbir şey yapmaz");
    }
    let r = Vyra::new(inbox, gate, body)
        .with_dry(dry)
        .with_internal(internal)
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await;
    ipc::unpublish();
    r?;
    Ok(())
}

/// CLI kontrol alt komutları: `send|ask`, `status`, `stop` (MCP'siz istemciler ve betikler için).
fn run_control_cli(args: &[String]) -> Option<i32> {
    match args.first().map(String::as_str) {
        Some("status") => {
            let as_json = args.iter().any(|a| a == "--json");
            let show_perf = args.iter().any(|a| a == "--perf");
            match vyra_core::control::status() {
                Ok(r) => {
                    if as_json {
                        if show_perf {
                            println!(
                                "{}",
                                serde_json::json!({"control": r, "perf": vyra_core::perf::summary()})
                            );
                        } else {
                            println!("{}", serde_json::to_string(&r).unwrap_or_default());
                        }
                    } else {
                        println!(
                            "online=true status={} client={} busy={} pid={}",
                            r.status,
                            r.client.as_deref().unwrap_or("none"),
                            r.busy.unwrap_or(false),
                            r.pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
                        );
                        if show_perf {
                            let s = vyra_core::perf::format_summary();
                            println!(
                                "perf={}",
                                if s.is_empty() {
                                    "(henüz ölçüm yok)"
                                } else {
                                    &s
                                }
                            );
                        }
                    }
                    Some(0)
                }
                Err(e) => {
                    if as_json {
                        println!(
                            "{}",
                            serde_json::json!({"ok": false, "status": "offline", "reply": e.to_string()})
                        );
                    } else {
                        eprintln!("hata: {e}");
                    }
                    Some(1)
                }
            }
        }
        Some("stop") => {
            vyra_core::cursor_fx::trigger_yield();
            match vyra_core::control::stop() {
                Ok(r) => {
                    println!("{}", r.reply);
                    Some(0)
                }
                Err(e) => {
                    eprintln!("hata: {e}");
                    Some(1)
                }
            }
        }
        Some("send" | "ask") => {
            let mut wait = true;
            let mut timeout_secs = 180u64;
            let mut source: Option<String> = None;
            let mut as_json = false;
            let mut parts: Vec<&str> = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--no-wait" => wait = false,
                    "--json" => as_json = true,
                    "--timeout" => {
                        i += 1;
                        if let Some(v) = args.get(i).and_then(|s| s.parse::<u64>().ok()) {
                            timeout_secs = v;
                        }
                    }
                    "--source" => {
                        i += 1;
                        source = args.get(i).cloned();
                    }
                    other => parts.push(other),
                }
                i += 1;
            }
            let task = parts.join(" ").trim().to_string();
            if task.is_empty() {
                eprintln!(
                    "kullanım: vyra-mcp send [--no-wait] [--timeout <sn>] [--source <ad>] [--json] <görev>"
                );
                return Some(2);
            }
            match vyra_core::control::dispatch(
                task,
                source.or_else(|| Some("cli".into())),
                wait,
                timeout_secs,
            ) {
                Ok(r) => {
                    if as_json {
                        println!("{}", serde_json::to_string(&r).unwrap_or_default());
                    } else if !r.reply.is_empty() {
                        println!("{}", r.reply);
                    } else {
                        println!("{}", r.status);
                    }
                    Some(i32::from(!r.ok))
                }
                Err(e) => {
                    if as_json {
                        println!(
                            "{}",
                            serde_json::json!({"ok": false, "status": "error", "reply": e.to_string()})
                        );
                    } else {
                        eprintln!("hata: {e}");
                    }
                    Some(1)
                }
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyra_core::{body::Monitor, focus::WindowInfo};

    fn monitors() -> Vec<Monitor> {
        vec![
            Monitor {
                name: "DP-2".into(),
                x: 1080,
                y: 0,
                width: 1920,
                height: 1080,
                primary: true,
            },
            Monitor {
                name: "DP-1".into(),
                x: 0,
                y: 0,
                width: 1080,
                height: 1920,
                primary: false,
            },
        ]
    }

    fn windows() -> Vec<WindowInfo> {
        vec![
            WindowInfo {
                id: "{1}".into(),
                class: "herdr-app".into(),
                caption: "Herdr".into(),
                output: "DP-1".into(),
                x: 0,
                y: 26,
                w: 1080,
                h: 1822,
                ..Default::default()
            },
            WindowInfo {
                id: "{2}".into(),
                class: "com.ktechpit.whatsie".into(),
                caption: "WhatsApp — Whatsie".into(),
                output: "DP-2".into(),
                x: 1080,
                y: 26,
                w: 1920,
                h: 982,
                ..Default::default()
            },
            WindowInfo {
                id: "{3}".into(),
                class: "vyra-app".into(),
                caption: "Vyra".into(),
                output: "DP-2".into(),
                x: 1810,
                y: 26,
                w: 460,
                h: 58,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn normalize_ve_olu_bolge_cozumu() {
        let ms = monitors();
        let (x, y) = resolve_xy(&ms, Some("DP-2"), Some(500), Some(500), None, None).unwrap();
        assert!(
            (2035..=2045).contains(&x) && (535..=545).contains(&y),
            "({x},{y})"
        );
        assert_eq!(
            resolve_xy(&ms, Some("DP-1"), Some(0), Some(0), None, None).unwrap(),
            (0, 0)
        );
        assert!(resolve_xy(&ms, None, None, None, Some(2000), Some(1500)).is_err());
        assert_eq!(
            resolve_xy(&ms, None, None, None, Some(1500), Some(500)).unwrap(),
            (1500, 500)
        );
    }

    #[test]
    fn yanlis_pencere_ve_panel_tiklamasi_reddedilir() {
        let ws = windows();
        assert!(guard_click_point(2000, 50, None, &ws).is_err());
        let err = guard_click_point(640, 680, Some("WhatsApp"), &ws).unwrap_err();
        assert!(err.contains("Herdr") && err.contains("DP-2"), "{err}");
        assert!(guard_click_point(2000, 500, Some("WhatsApp"), &ws).is_ok());
    }

    #[test]
    fn tehlikeli_tuslar_engellenir() {
        assert!(is_blocked_key("Super+L"));
        assert!(is_blocked_key("ctrl+alt+del"));
        assert!(is_blocked_key("ctrl+alt+F2"));
        assert!(!is_blocked_key("ctrl+k"));
        assert!(!is_blocked_key("ctrl+shift+t"));
        assert!(!is_blocked_key("Enter"));
    }

    #[test]
    fn engellenen_tus_ailesi_tam() {
        // Güç/uyku/sysrq tek başına; büyük-küçük harf ve Super takma adları fark etmez.
        for k in [
            "power", "Sleep", "SysRq", "Super+l", "meta+L", "win+l", "cmd+l",
        ] {
            assert!(is_blocked_key(k), "{k} engellenmeli");
        }
        // Ctrl+Alt+F1..F12 ve Ctrl+Alt+Delete/Backspace engelli; F0, F13 ve tek başına Ctrl+F2 serbest.
        for n in 1..=12 {
            assert!(is_blocked_key(&format!("ctrl+alt+f{n}")), "f{n}");
        }
        for k in ["ctrl+alt+backspace", "Control+Alt+Delete"] {
            assert!(is_blocked_key(k), "{k}");
        }
        for k in [
            "ctrl+alt+f0",
            "ctrl+alt+f13",
            "ctrl+f2",
            "alt+f4",
            "super+d",
            "ctrl+alt+t",
            "l",
            "ctrl+l",
        ] {
            assert!(!is_blocked_key(k), "{k} serbest olmalı");
        }
    }

    #[test]
    fn koordinat_sinirlari() {
        let ms = monitors();
        // rx/ry 0..1000; 1001 reddedilir, 1000 monitörün son pikseline düşer (dışına değil).
        assert!(resolve_xy(&ms, Some("DP-2"), Some(1001), Some(0), None, None).is_err());
        assert!(resolve_xy(&ms, Some("DP-2"), Some(0), Some(1001), None, None).is_err());
        assert_eq!(
            resolve_xy(&ms, Some("DP-2"), Some(1000), Some(1000), None, None).unwrap(),
            (1080 + 1919, 1079)
        );
        // Ham koordinat: monitör kenarları (iki monitör bitişik), negatif ve sağ dışı reddedilir.
        assert!(resolve_xy(&ms, None, None, None, Some(0), Some(0)).is_ok());
        assert!(resolve_xy(&ms, None, None, None, Some(1079), Some(1919)).is_ok());
        assert!(resolve_xy(&ms, None, None, None, Some(2999), Some(1079)).is_ok());
        for (x, y) in [(-1, 0), (0, -1), (3000, 0), (2999, 1080), (1079, 1920)] {
            let e = resolve_xy(&ms, None, None, None, Some(x), Some(y)).unwrap_err();
            assert!(e.contains("REDDEDİLDİ"), "({x},{y}): {e}");
        }
        // Eksik argüman.
        assert!(resolve_xy(&ms, None, None, None, Some(5), None).is_err());
        assert!(resolve_xy(&ms, Some("DP-2"), Some(5), None, None, None).is_err());
    }

    #[test]
    fn tiklama_koruma_ayrintilari() {
        let mut ws = windows();
        // Küçültülmüş pencere ve boş `app` tıklamayı engellemez; pill'in küçültülmüşü de engel değildir.
        assert!(guard_click_point(1500, 500, Some("  "), &ws).is_ok());
        ws[2].minimized = true;
        assert!(guard_click_point(2000, 50, None, &ws).is_ok());
        ws[2].minimized = false;
        // Pill'in kenarı dahil, bir piksel dışı serbest.
        assert!(guard_click_point(1810, 26, None, &ws).is_err());
        assert!(guard_click_point(1809, 26, None, &ws).is_ok());
        assert!(guard_click_point(2270, 26, None, &ws).is_ok());
        // Pencere listesinde olmayan uygulama için engelleme yok (liste eksik olabilir).
        assert!(guard_click_point(10, 10, Some("hiç-yok-uygulama"), &ws).is_ok());
        // Geniş bir Vyra penceresi (ayarlar, w >= 600) pill sayılmaz.
        ws.push(WindowInfo {
            id: "{4}".into(),
            class: "vyra-app".into(),
            caption: "Ayarlar".into(),
            output: "DP-1".into(),
            x: 100,
            y: 100,
            w: 900,
            h: 700,
            ..Default::default()
        });
        assert!(guard_click_point(500, 500, None, &ws).is_ok());
    }

    /// Araç sürümlerinin tek kaynağı: yalnız yan etkisiz araçlar salt-okunur işaretli olmalı.
    #[test]
    fn arac_listesi_ve_salt_okunur_ipucu() {
        const RO: [&str; 6] = [
            "monitors",
            "windows",
            "snapshot",
            "screenshot",
            "projects",
            "vyra_status",
        ];
        let tools = Vyra::tool_router().list_all();
        assert_eq!(
            tools.len(),
            26,
            "araç sayısı belgelerle (26) tutarlı olmalı"
        );
        for t in &tools {
            let ro = t.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true);
            assert_eq!(ro, RO.contains(&&*t.name), "{}: readOnlyHint", t.name);
        }
    }

    #[tokio::test]
    async fn act_batch_bos_fazla_engelli_tus_ve_kuru_mod() {
        let step = |action: &str, combo: Option<&str>| BatchStep {
            action: action.into(),
            target: None,
            op: None,
            app: None,
            id: None,
            x: None,
            y: None,
            monitor: None,
            rx: None,
            ry: None,
            button: None,
            text: None,
            clear: None,
            enter: None,
            paste: None,
            combo: combo.map(str::to_string),
            direction: None,
            amount: None,
            ms: Some(10),
        };
        let v = vyra_for_test();
        assert_eq!(
            v.act_batch(Parameters(ActBatchArgs { steps: vec![] }))
                .await
                .unwrap()
                .is_error,
            Some(true)
        );
        assert_eq!(
            v.act_batch(Parameters(ActBatchArgs {
                steps: (0..9).map(|_| step("wait", None)).collect(),
            }))
            .await
            .unwrap()
            .is_error,
            Some(true)
        );
        // Engelli tuş ön doğrulamada yakalanır (önceki adım bile çalışmaz).
        let blocked = v
            .act_batch(Parameters(ActBatchArgs {
                steps: vec![step("wait", None), step("key", Some("Super+L"))],
            }))
            .await
            .unwrap();
        assert_eq!(blocked.is_error, Some(true));
        // Kuru çalıştırmada not döner.
        let dry_v = vyra_for_test().with_dry(true);
        let dry_r = dry_v
            .act_batch(Parameters(ActBatchArgs {
                steps: vec![step("wait", None)],
            }))
            .await
            .unwrap();
        assert_ne!(dry_r.is_error, Some(true));
    }

    #[tokio::test]
    async fn ic_oturumda_oz_yineleme_engellenir() {
        let v = vyra_for_test().with_internal(true);
        let r = v
            .vyra_delegate(Parameters(DelegateArgs {
                task: "test".into(),
                source: None,
                wait: Some(true),
                timeout_secs: Some(10),
            }))
            .await
            .unwrap();
        assert_eq!(r.is_error, Some(true));
        let r2 = v.vyra_stop().await.unwrap();
        assert_eq!(r2.is_error, Some(true));
    }

    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn vyra_for_test() -> Vyra {
        let (body, _) = vyra_body::default_body();
        Vyra::new(Arc::new(Inbox::default()), Arc::default(), body)
    }

    /// Onay kartı açıkken hiçbir giriş aracı eyleme geçemez (modelin karta kendisi tıklamasını önler);
    /// kart kalkınca eylem yeniden mümkündür.
    #[tokio::test]
    async fn onay_karti_acikken_girisler_kapali() {
        let _g = ENV.lock().await;
        let d = std::env::temp_dir().join(format!("vyra-mcp-test-{}", std::process::id()));
        std::env::set_var("VYRA_DATA_DIR", &d);
        let _ = std::fs::remove_dir_all(&d);
        let v = vyra_for_test();
        assert!(v.act().await.is_ok(), "kart yokken eylem serbest");
        let p = vyra_core::confirm::request("poweroff").unwrap();
        let e = v.act().await.err().expect("kart açıkken engellenmeli");
        assert_eq!(e, vyra_core::confirm::INPUT_BLOCKED);
        vyra_core::confirm::resolve(&p.id).unwrap();
        assert!(v.act().await.is_ok(), "karar sonrası eylem yeniden açık");
        std::env::remove_var("VYRA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Tekrar koruması anahtarı: aynı anahtar 4. kez engellenir, farklı anahtar sayacı sıfırlar.
    #[test]
    fn tekrar_korumasi_anahtara_gore() {
        let v = vyra_for_test();
        let k = |s: &str| v.repeated(s.to_string());
        assert!(!k("a") && !k("a") && !k("a"));
        assert!(k("a"), "4. aynı eylem engellenmeli");
        assert!(!k("b"), "farklı eylem sayacı sıfırlar");
        assert!(!k("a"));
    }

    #[test]
    fn kuru_calistirma_yalniz_yan_etkiyi_keser() {
        for (t, a) in [
            ("system", "shutdown"),
            ("system", "kill_app"),
            ("system", "brightness"),
            ("system", "lock"),
            ("media", "pause"),
            ("media", "volume_set"),
            ("memory", "remember"),
            ("memory", "forget"),
            ("code", "x"),
        ] {
            assert!(dry_mutates(t, a), "{t} {a} kuru modda engellenmeli");
        }
        for (t, a) in [
            ("system", "info"),
            ("system", "list_apps"),
            ("system", "find_file"),
            ("media", "status"),
            ("memory", "list"),
            ("memory", "search"),
        ] {
            assert!(!dry_mutates(t, a), "{t} {a} salt-okunur, çalışmalı");
        }
    }

    #[test]
    fn bayat_gozlem_tiklama_korumasi_yeni_pencereyi_yakalar() {
        let ws = windows();
        let cur = vyra_core::focus::Focus {
            id: "{2}".into(),
            class: "com.ktechpit.whatsie".into(),
            caption: "WhatsApp — Whatsie".into(),
            output: "DP-2".into(),
        };
        // Odak {1}'den {2}'ye değişti ve (2000, 500) yeni pencerenin üstünde, app verilmedi → engelle!
        assert!(guard_stale_click(2000, 500, None, Some("{1}"), Some(&cur), &ws).is_err());
        // app açıkça verilmişse veya odak değişmemişse serbest:
        assert!(
            guard_stale_click(2000, 500, Some("WhatsApp"), Some("{1}"), Some(&cur), &ws).is_ok()
        );
        assert!(guard_stale_click(2000, 500, None, Some("{2}"), Some(&cur), &ws).is_ok());
        // Tıklama başka monitördeki eski pencereye ({1}, x=200, y=200) ise engelleme:
        assert!(guard_stale_click(200, 200, None, Some("{1}"), Some(&cur), &ws).is_ok());
    }

    #[tokio::test]
    async fn kuru_calistirmada_eylem_araci_notla_doner() {
        let v = vyra_for_test().with_dry(true);
        let r = v.dry_note("click").expect("kuru modda not dönmeli");
        assert_ne!(r.is_error, Some(true), "hata değil, bilgi notu");
        assert!(
            vyra_for_test().dry_note("click").is_none(),
            "gerçek modda not yok"
        );
    }
}
