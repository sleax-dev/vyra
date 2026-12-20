//! Bu bilgisayarın otomatik, sıfır-yapılandırmalı profili: işletim sistemi, masaüstü, dock sırası,
//! kurulu uygulamalar, varsayılan tarayıcı, proje klasör adları ve dinamik Whisper ses sözlüğü.
//! Yalnız yerel üstveri okur (dosya içeriği taramaz); hiçbir veri dışarı gönderilmez.
use crate::launch::{self, fold, DesktopApp};
use crate::memory::Memory;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct DockItem {
    pub index: usize,
    pub name: String,
    pub desktop_id: Option<String>,
    pub comment: String,
    pub is_folder: bool,
}

#[derive(Debug, Clone)]
pub struct MachineProfile {
    pub os: String,
    pub desktop: String,
    pub session: String,
    pub user: String,
    pub default_browser: Option<String>,
    pub dock: Vec<DockItem>,
    pub apps: Vec<DesktopApp>,
    pub project_dirs: Vec<(String, String)>, // (root_label, folder_name)
}

static PROFILE_CACHE: Mutex<Option<(Instant, MachineProfile)>> = Mutex::new(None);
static VOCAB_CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);

const PROFILE_TTL: Duration = Duration::from_secs(60);
const VOCAB_TTL: Duration = Duration::from_secs(15);

/// Önbelleği temizler (hafıza veya kurulu uygulama değiştiğinde anında yansısın).
pub fn invalidate_cache() {
    if let Ok(mut g) = PROFILE_CACHE.lock() {
        *g = None;
    }
    if let Ok(mut g) = VOCAB_CACHE.lock() {
        *g = None;
    }
}

/// Bilgisayar profilini döndürür (60 sn önbellekli, <25 ms).
pub fn profile() -> MachineProfile {
    if let Ok(g) = PROFILE_CACHE.lock() {
        if let Some((t, ref p)) = *g {
            if t.elapsed() < PROFILE_TTL {
                return p.clone();
            }
        }
    }
    let p = discover();
    if let Ok(mut g) = PROFILE_CACHE.lock() {
        *g = Some((Instant::now(), p.clone()));
    }
    p
}

fn discover() -> MachineProfile {
    let os = detect_os();
    let desktop =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| std::env::consts::OS.into());
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    #[cfg(all(unix, not(target_os = "macos")))]
    let apps = launch::all_desktop_entries();
    #[cfg(target_os = "macos")]
    let apps = discover_macos_apps();
    #[cfg(windows)]
    let apps = discover_windows_apps();
    #[cfg(not(any(unix, windows)))]
    let apps = Vec::new();

    let default_browser = detect_default_browser(&apps);
    let dock = discover_dock(&apps);
    let project_dirs = discover_project_dirs();

    MachineProfile {
        os,
        desktop,
        session,
        user,
        default_browser,
        dock,
        apps,
        project_dirs,
    }
}

fn detect_os() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
            for line in text.lines() {
                if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                    return v.trim().trim_matches('"').to_string();
                }
            }
        }
        "Linux".into()
    }
    #[cfg(target_os = "macos")]
    {
        let ver = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if ver.is_empty() {
            "macOS".into()
        } else {
            format!("macOS {ver}")
        }
    }
    #[cfg(target_os = "windows")]
    {
        "Windows".into()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        std::env::consts::OS.into()
    }
}

fn detect_default_browser(apps: &[DesktopApp]) -> Option<String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = std::process::Command::new("xdg-settings")
            .args(["get", "default-web-browser"])
            .output()
            .ok()?;
        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if id.is_empty() {
            return None;
        }
        let stem = id.strip_suffix(".desktop").unwrap_or(&id);
        apps.iter()
            .find(|a| a.id.eq_ignore_ascii_case(stem))
            .map(|a| a.name.clone())
            .or_else(|| Some(stem.rsplit('.').next().unwrap_or(stem).to_string()))
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = apps;
        None
    }
}

/// URL yüzde kodlamasını çözer (`%C4%B0ndirilenler` → `İndirilenler`).
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn resolve_desktop_id(id_raw: &str, apps: &[DesktopApp]) -> (String, String, Option<String>) {
    let clean = id_raw
        .trim()
        .strip_prefix("applications:")
        .unwrap_or(id_raw.trim());
    let stem = clean.strip_suffix(".desktop").unwrap_or(clean);
    if let Some(a) = apps.iter().find(|a| a.id.eq_ignore_ascii_case(stem)) {
        let note = if !a.comment.is_empty() {
            a.comment.clone()
        } else {
            a.generic_name.clone()
        };
        return (a.name.clone(), note, Some(a.id.clone()));
    }
    let short = stem.rsplit('.').next().unwrap_or(stem);
    (short.to_string(), String::new(), Some(stem.to_string()))
}

/// kdockw (`~/.config/kdockwrc`) DockEntries JSON veya PinnedLaunchers ayrıştırıcı.
pub fn parse_kdockwrc(text: &str, apps: &[DesktopApp]) -> Vec<DockItem> {
    let mut items = Vec::new();
    // 1) Öncelik: DockEntries JSON (tam soldan sağa sıra + klasör yığınları).
    for line in text.lines() {
        if let Some(raw_json) = line.strip_prefix("DockEntries=") {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json.trim()) {
                if let Some(arr) = val.get("entries").and_then(|e| e.as_array()) {
                    for e in arr {
                        let typ = e.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        let url = e.get("url").and_then(|v| v.as_str()).unwrap_or("");
                        if url.is_empty() || typ == "builtInWidget" {
                            continue;
                        }
                        if url.starts_with("applications:") {
                            let (name, comment, did) = resolve_desktop_id(url, apps);
                            items.push(DockItem {
                                index: items.len() + 1,
                                name,
                                desktop_id: did,
                                comment,
                                is_folder: false,
                            });
                        } else if let Some(path_str) = url.strip_prefix("file://") {
                            let decoded = percent_decode(path_str);
                            let label = Path::new(&decoded)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or(decoded);
                            items.push(DockItem {
                                index: items.len() + 1,
                                name: label,
                                desktop_id: None,
                                comment: "klasör".into(),
                                is_folder: true,
                            });
                        }
                    }
                    if !items.is_empty() {
                        return items;
                    }
                }
            }
        }
    }
    // 2) Yedek: PinnedLaunchers=...
    for line in text.lines() {
        if let Some(list) = line.strip_prefix("PinnedLaunchers=") {
            for entry in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let (name, comment, did) = resolve_desktop_id(entry, apps);
                items.push(DockItem {
                    index: items.len() + 1,
                    name,
                    desktop_id: did,
                    comment,
                    is_folder: false,
                });
            }
        }
    }
    items
}

/// Standart KDE Plasma görev yöneticisi sabitleri (`plasma-org.kde.plasma.desktop-appletsrc`).
fn parse_plasma_launchers(text: &str, apps: &[DesktopApp]) -> Vec<DockItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("launchers=") {
            for entry in rest.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !entry.starts_with("applications:") {
                    continue;
                }
                let (name, comment, did) = resolve_desktop_id(entry, apps);
                if seen.insert(fold(&name)) {
                    items.push(DockItem {
                        index: items.len() + 1,
                        name,
                        desktop_id: did,
                        comment,
                        is_folder: false,
                    });
                }
            }
        }
    }
    items
}

#[cfg(target_os = "macos")]
fn discover_macos_apps() -> Vec<DesktopApp> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(h.join("Applications"));
    }
    let mut out = Vec::new();
    for dir in dirs {
        let user_local =
            dir.to_string_lossy().contains("/Users/") || dir == Path::new("/Applications");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "app") {
                continue;
            }
            let name = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if name.is_empty() {
                continue;
            }
            out.push(DesktopApp {
                id: name.to_lowercase(),
                path: p,
                name: name.clone(),
                names: vec![name],
                generic_name: String::new(),
                comment: String::new(),
                keywords: vec![],
                icon: String::new(),
                wm_class: String::new(),
                user_local,
            });
        }
    }
    out
}

#[cfg(windows)]
fn discover_windows_apps() -> Vec<DesktopApp> {
    let Ok(o) = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-StartApps | Select-Object -First 80 Name,AppID | ConvertTo-Json -Compress",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !o.status.success() {
        return Vec::new();
    }
    let vals: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
    vals.into_iter()
        .filter_map(|v| {
            let name = v["Name"].as_str()?.trim().to_string();
            let id = v["AppID"].as_str().unwrap_or(&name).to_string();
            (!name.is_empty()).then(|| DesktopApp {
                id,
                path: PathBuf::new(),
                name: name.clone(),
                names: vec![name],
                generic_name: String::new(),
                comment: String::new(),
                keywords: vec![],
                icon: String::new(),
                wm_class: String::new(),
                user_local: true,
            })
        })
        .collect()
}

fn discover_dock(apps: &[DesktopApp]) -> Vec<DockItem> {
    #[cfg(target_os = "macos")]
    {
        let _ = apps;
        let Ok(o) = std::process::Command::new("defaults")
            .args(["read", "com.apple.dock", "persistent-apps"])
            .output()
        else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some((_, rest)) = line.split_once("\"file-label\" = ") {
                let name = rest
                    .trim()
                    .trim_end_matches(';')
                    .trim_matches('"')
                    .to_string();
                if !name.is_empty() {
                    items.push(DockItem {
                        index: items.len() + 1,
                        name,
                        desktop_id: None,
                        comment: String::new(),
                        is_folder: false,
                    });
                }
            }
        }
        return items;
    }
    #[cfg(windows)]
    {
        let _ = apps;
        let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
            return Vec::new();
        };
        let tb = appdata.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        let Ok(rd) = std::fs::read_dir(tb) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                let name = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if !name.is_empty() {
                    items.push(DockItem {
                        index: items.len() + 1,
                        name,
                        desktop_id: None,
                        comment: String::new(),
                        is_folder: false,
                    });
                }
            }
        }
        return items;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Vec::new();
        };
        let cfg = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));

        if let Ok(text) = std::fs::read_to_string(cfg.join("kdockwrc")) {
            let items = parse_kdockwrc(&text, apps);
            if !items.is_empty() {
                return items;
            }
        }
        if let Ok(text) =
            std::fs::read_to_string(cfg.join("plasma-org.kde.plasma.desktop-appletsrc"))
        {
            let items = parse_plasma_launchers(&text, apps);
            if !items.is_empty() {
                return items;
            }
        }
        // GNOME Shell Dash favori uygulamaları (Ubuntu, Fedora, Pop!_OS vb.)
        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.shell", "favorite-apps"])
            .output()
        {
            if out.status.success() {
                let raw = String::from_utf8_lossy(&out.stdout);
                let mut items = Vec::new();
                for part in raw.split('\'') {
                    if let Some(id) = part.strip_suffix(".desktop") {
                        let found = apps.iter().find(|a| a.id.eq_ignore_ascii_case(id));
                        let name = found
                            .map(|a| a.name.clone())
                            .unwrap_or_else(|| id.to_string());
                        let comment = found.map(|a| a.comment.clone()).unwrap_or_default();
                        items.push(DockItem {
                            index: items.len() + 1,
                            name,
                            desktop_id: Some(id.to_string()),
                            comment,
                            is_folder: false,
                        });
                    }
                }
                if !items.is_empty() {
                    return items;
                }
            }
        }
        Vec::new()
    }
}

/// Yaygın proje klasörlerinin yalnız 1. düzey dizin adlarını listeler (dosya içeriğine bakmaz).
fn discover_project_dirs() -> Vec<(String, String)> {
    let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sub in ["project", "projects", "Projects", "dev", "Code"] {
        let dir = home.join(sub);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<String> = rd
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                (!n.starts_with('.')).then_some(n)
            })
            .collect();
        names.sort();
        for n in names.into_iter().take(16) {
            out.push((format!("~/{sub}"), n));
        }
        if out.len() >= 20 {
            break;
        }
    }
    out
}

/// Sistem istemine eklenecek ultra-kompakt bilgisayar profili (≤320 karakter, ~80 jeton — limit dostu).
/// Proje/dosya listesi gereksiz jeton yakmasın diye buraya konmaz; gerektiğinde `system(find_file)` ile bulunur.
pub fn prompt_summary() -> String {
    let p = profile();
    let mut lines = Vec::new();
    let browser = p
        .default_browser
        .as_deref()
        .map(|b| format!(" · Tarayıcı: {b}"))
        .unwrap_or_default();
    lines.push(format!("[PC] {} · {}{browser}", p.os, p.desktop));

    if !p.dock.is_empty() {
        let dock_str: Vec<String> = p
            .dock
            .iter()
            .map(|d| format!("{}.{}", d.index, d.name))
            .collect();
        lines.push(format!("Dock: {}", dock_str.join(" ")));
    }

    let dock_folded: HashSet<String> = p.dock.iter().map(|d| fold(&d.name)).collect();
    let mut notable = Vec::new();
    let mut seen = HashSet::new();
    for a in &p.apps {
        if !a.user_local {
            continue;
        }
        let fa = fold(&a.name);
        if fa.contains("vyra") || dock_folded.contains(&fa) || !seen.insert(fa) {
            continue;
        }
        notable.push(a.name.clone());
        if notable.len() >= 8 {
            break;
        }
    }
    if !notable.is_empty() {
        lines.push(format!("Uygulamalar: {}", notable.join(", ")));
    }
    lines.join("\n")
}

/// Whisper `initial_prompt` için canlı, bu bilgisayara özel dinamik kelime listesi (en çok 28 terim).
/// Açık pencereler + dock uygulamaları + kullanıcı uygulamaları + kalıcı hafıza sözlüğü + proje adları.
pub fn stt_vocab() -> Vec<String> {
    if let Ok(g) = VOCAB_CACHE.lock() {
        if let Some((t, ref v)) = *g {
            if t.elapsed() < VOCAB_TTL {
                return v.clone();
            }
        }
    }
    let vocab = build_stt_vocab();
    if let Ok(mut g) = VOCAB_CACHE.lock() {
        *g = Some((Instant::now(), vocab.clone()));
    }
    vocab
}

fn build_stt_vocab() -> Vec<String> {
    const BASE_ALREADY_IN_PROMPT: &[&str] = &[
        "spotify",
        "discord",
        "youtube",
        "zenbrowser",
        "zen",
        "whatsapp",
        "steam",
        "google",
        "chrome",
    ];
    let mut out = Vec::new();
    let mut seen: HashSet<String> = BASE_ALREADY_IN_PROMPT
        .iter()
        .map(|s| s.to_string())
        .collect();

    let mut push = |raw: &str| {
        if out.len() >= 28 {
            return;
        }
        let s = raw.trim();
        let cc = s.chars().count();
        if !(2..=22).contains(&cc) || s.split_whitespace().count() > 2 {
            return;
        }
        let f = fold(s);
        if f.len() < 2 || f.contains("vyra") || f.contains("xdg") || f.contains("plasma") {
            return;
        }
        if seen.insert(f) {
            out.push(s.to_string());
        }
    };

    // 1) Kullanıcının kalıcı hafızasındaki özel sözcükler/kişiler/takma adlar (en yüksek öncelik).
    let mem = Memory::load();
    for term in mem.vocab_terms(14) {
        push(&term);
    }

    // 2) Sık kullanılan yapay zekâ ve masaüstü terimleri.
    for term in ["Claude", "Dock", "Antigravity"] {
        push(term);
    }

    // 3) Dock'ta sabitlenmiş uygulamalar (Herdr, Dolphin vb.).
    let p = profile();
    for d in &p.dock {
        if !d.is_folder {
            push(&d.name);
        }
    }

    // 4) Şu an açık olan pencerelerin uygulama adları (o an ekranda ne varsa Whisper onu bilsin!).
    for w in crate::focus::read_windows() {
        let short = w.class.rsplit('.').next().unwrap_or(&w.class);
        let clean = short.strip_suffix("-app").unwrap_or(short);
        push(clean);
    }

    // 5) Kullanıcının yerel kurulu uygulamaları (~/.local/share/applications + flatpak).
    for a in &p.apps {
        if a.user_local {
            push(&a.name);
        }
    }

    // 5b) Sistem dizininde kurulu sık kullanılan ama Whisper'ın bozabildiği uygulamalar (OBS, VLC, GIMP, Blender vb.).
    const POPULAR_TRICKY: &[(&str, &str)] = &[
        ("obs", "OBS"),
        ("vlc", "VLC"),
        ("gimp", "GIMP"),
        ("blender", "Blender"),
        ("obsidian", "Obsidian"),
        ("telegram", "Telegram"),
        ("slack", "Slack"),
        ("audacity", "Audacity"),
        ("krita", "Krita"),
        ("inkscape", "Inkscape"),
        ("cursor", "Cursor"),
        ("vscode", "VS Code"),
        ("code", "VS Code"),
    ];
    for &(needle, label) in POPULAR_TRICKY {
        if p.apps
            .iter()
            .any(|a| fold(&a.id).contains(needle) || fold(&a.name).contains(needle))
        {
            push(label);
        }
    }

    // 6) Kullanıcının proje klasör adları.
    for (_, name) in &p.project_dirs {
        push(name);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_turkce_ve_kdockwrc_ayristirma() {
        assert_eq!(
            percent_decode("/home/u/%C4%B0ndirilenler"),
            "/home/u/İndirilenler"
        );
        let apps = vec![DesktopApp {
            id: "herdr-app".into(),
            path: PathBuf::from("/tmp/herdr-app.desktop"),
            name: "Herdr".into(),
            names: vec!["Herdr".into()],
            generic_name: String::new(),
            comment: "Terminals and coding agents".into(),
            keywords: vec![],
            icon: "herdr-app".into(),
            wm_class: "herdr-app".into(),
            user_local: true,
        }];
        let rc = r#"[General]
DockEntries={"entries":[{"type":"task","url":"applications:herdr-app.desktop"},{"type":"builtInWidget","url":""},{"type":"folderStack","url":"file:///home/u/%C4%B0ndirilenler"}],"version":5}
"#;
        let items = parse_kdockwrc(rc, &apps);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Herdr");
        assert_eq!(items[0].index, 1);
        assert_eq!(items[1].name, "İndirilenler");
        assert!(items[1].is_folder);
    }
}
