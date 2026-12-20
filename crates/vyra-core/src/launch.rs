//! Ekrana bakmadan yapılan işler: uygulama, adres, dosya veya klasör açma.
//! "Zen Browser'ı aç" gibi istekler ekran görüntüsü ve tıklama turu olmadan, işletim sisteminin
//! kendi açıcısıyla saniyenin altında biter. Uygulama zaten açıksa açıcılar çoğunlukla onu öne getirir.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Açılan şeyin kısa açıklaması (ajana dönen metin).
pub fn open(target: &str) -> Result<String, String> {
    open_with(target, None)
}

/// İsteğe bağlı `app` ile açar: örn. `open_with("https://youtube.com", Some("Zen Browser"))`.
/// Uygulama zaten açıksa KWin üzerinden öne getirir (Linux/KDE).
pub fn open_with(target: &str, app: Option<&str>) -> Result<String, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("boş hedef".into());
    }
    let app = app.map(str::trim).filter(|s| !s.is_empty());
    if let Some(url) = as_url(t) {
        if let Some(a) = app {
            return open_url_in_app(&url, a);
        }
        spawn_opener(&url)?;
        if url.starts_with("http://") || url.starts_with("https://") {
            let via = default_browser_name()
                .map(|b| format!(" ({b})"))
                .unwrap_or_default();
            return Ok(format!("açıldı{via}: {url}"));
        }
        return Ok(format!("açıldı: {url}"));
    }
    let p = expand_home(t);
    if p.exists() {
        if runnable(&p) {
            return Err(format!(
                "{} çalıştırılabilir bir dosya; güvenlik için açılmadı",
                p.display()
            ));
        }
        if let Some(a) = app {
            return open_url_in_app(&p.display().to_string(), a);
        }
        spawn_opener(&p.display().to_string())?;
        return Ok(format!("açıldı: {}", p.display()));
    }
    // Uygulama zaten açıksa KWin'de öne getir (yeni pencere açıp odağı karıştırmasın).
    let wins = crate::focus::read_windows();
    if let Some(w) = crate::focus::find_window(&wins, t) {
        if crate::focus::activate_window(&w.id).is_ok() {
            return Ok(format!(
                "uygulama öne getirildi: {} (\"{}\")",
                w.class, w.caption
            ));
        }
    }
    open_app(t)
}

fn default_browser_name() -> Option<String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = Command::new("xdg-settings")
            .args(["get", "default-web-browser"])
            .output()
            .ok()?;
        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if id.is_empty() {
            return None;
        }
        let stem = id.strip_suffix(".desktop").unwrap_or(&id);
        let short = stem.rsplit('.').next().unwrap_or(stem);
        find_desktop(short)
            .map(|(_, label)| label)
            .or_else(|| Some(short.to_string()))
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    None
}

fn open_url_in_app(target: &str, app: &str) -> Result<String, String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let (file, label) =
            find_desktop(app).ok_or_else(|| format!("\"{app}\" adlı uygulama bulunamadı"))?;
        run(Command::new("gio").arg("launch").arg(&file).arg(target))?;
        Ok(format!("{label} içinde açıldı: {target}"))
    }
    #[cfg(target_os = "macos")]
    {
        run(Command::new("open").args(["-a", app, target]))?;
        Ok(format!("{app} içinde açıldı: {target}"))
    }
    #[cfg(windows)]
    {
        let _ = app;
        spawn_opener(target)?;
        Ok(format!("açıldı: {target}"))
    }
}

/// "youtube.com", "https://x.y/z", "spotify:search:...", "steam://..." → adres; boşluklu veya noktasız metin adres değildir.
fn as_url(t: &str) -> Option<String> {
    const SCHEMES: &[&str] = &[
        "http://",
        "https://",
        "spotify:",
        "steam://",
        "discord://",
        "mailto:",
        "vscode://",
    ];
    if SCHEMES.iter().any(|s| t.starts_with(s)) {
        return Some(t.into());
    }
    let host = t.split('/').next()?;
    let tld = host.rsplit('.').next()?;
    (!t.contains(char::is_whitespace)
        && host.contains('.')
        && tld.len() >= 2
        && tld.chars().all(|c| c.is_ascii_alphabetic()))
    .then(|| format!("https://{t}"))
}

/// Sesten gelen yolla program çalıştırılmasın: açıcılar (özellikle Windows'ta) bunları çalıştırır.
fn runnable(p: &Path) -> bool {
    if p.is_dir() {
        return false;
    }
    const EXT: &[&str] = &[
        "exe", "bat", "cmd", "com", "ps1", "vbs", "msi", "lnk", "scr", "sh", "desktop", "appimage",
        "app", "command", "run", "bin",
    ];
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    #[cfg(unix)]
    let exec_bit = {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let exec_bit = false;
    exec_bit || EXT.contains(&ext.as_str())
}

fn expand_home(t: &str) -> PathBuf {
    match (t.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(h)) => Path::new(&h).join(rest),
        _ => PathBuf::from(t),
    }
}

fn run(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn spawn_opener(what: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return run(Command::new("open").arg(what));
    #[cfg(windows)]
    return run(Command::new("explorer").arg(what));
    #[cfg(all(unix, not(target_os = "macos")))]
    run(Command::new("xdg-open").arg(what))
}

/// Eşleştirme için sadeleştirir: küçük harf, Türkçe harfler Latin karşılığı, harf/rakam dışı atılır.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// İsteğe göre uygulama puanı: tam ad > adla başlama > ad içinde > anahtar kelime/tür > yakın yazım. 0 = eşleşmedi.
pub fn score(query: &str, names: &[&str], extra: &[&str]) -> u32 {
    let q = fold(query);
    if q.len() < 2 {
        return 0;
    }
    let mut best = 0;
    for n in names.iter().map(|n| fold(n)).filter(|n| !n.is_empty()) {
        best = best.max(if n == q {
            100
        } else if n.starts_with(&q) || q.starts_with(&n) && n.len() >= 3 {
            80
        } else if n.contains(&q) {
            60
        } else {
            0
        });
    }
    if best == 0 && extra.iter().any(|e| fold(e) == q) {
        best = 40;
    }
    // Whisper fonetik yazım kayması (ör. "herder" → "herdr", "whatsap" → "whatsapp", "spottify" → "spotify")
    if best == 0 && q.len() >= 4 {
        for n in names.iter().map(|n| fold(n)).filter(|n| n.len() >= 4) {
            let max_d = if n.len() >= 7 && q.len() >= 7 { 2 } else { 1 };
            if edits(&q, &n) <= max_d {
                best = best.max(55);
            }
        }
    }
    best
}

/// Kurulu bir `.desktop` uygulamasının çözümlenmiş özeti (makine profili ve uygulama arama için).
#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub names: Vec<String>,
    pub generic_name: String,
    pub comment: String,
    pub keywords: Vec<String>,
    pub icon: String,
    pub wm_class: String,
    pub user_local: bool,
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_app(name: &str) -> Result<String, String> {
    let (file, label) =
        find_desktop(name).ok_or_else(|| format!("\"{name}\" adlı uygulama bulunamadı"))?;
    // gio, Exec satırındaki alan kodlarını ve başlatma bildirimini kendisi işler (Exec'i biz çözmeyiz).
    let launched = run(Command::new("gio").arg("launch").arg(&file)).or_else(|_| {
        let id = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        run(Command::new("gtk-launch").arg(id))
    });
    launched.map(|_| format!("uygulama açıldı: {label}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let mut v = vec![data_home.join("applications")];
    let sys =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    v.extend(
        sys.split(':')
            .filter(|s| !s.is_empty())
            .map(|d| Path::new(d).join("applications")),
    );
    v.push(data_home.join("flatpak/exports/share/applications"));
    v.push("/var/lib/flatpak/exports/share/applications".into());
    v.push("/var/lib/snapd/desktop/applications".into());
    v
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn all_desktop_entries() -> Vec<DesktopApp> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let user_dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("applications");
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for dir in desktop_dirs() {
        let is_user = dir == user_dir || dir.starts_with(&home);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "desktop") || !seen.insert(e.file_name()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Some(d) = parse_entry(&text) else {
                continue;
            };
            let id = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let name = d.names.first().cloned().unwrap_or_else(|| id.clone());
            out.push(DesktopApp {
                id,
                path,
                name,
                names: d.names,
                generic_name: d.generic_name,
                comment: d.comment,
                keywords: d.keywords,
                icon: d.icon,
                wm_class: d.wm_class,
                user_local: is_user,
            });
        }
    }
    out
}

/// En iyi eşleşen .desktop dosyası ve görünen adı. Aynı kimlik önce kullanıcının dizininden alınır.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn find_desktop(name: &str) -> Option<(PathBuf, String)> {
    // Önce kullanıcının öğrettiği takma adlara bak (örn. "hayvan simgeli uygulama" → "Herdr").
    let resolved = crate::memory::Memory::load().resolve_alias(name);
    let query = resolved.as_deref().unwrap_or(name);
    let mut best: Option<(u32, PathBuf, String)> = None;
    for app in all_desktop_entries() {
        let mut names: Vec<&str> = app.names.iter().map(String::as_str).collect();
        names.push(app.id.rsplit('.').next().unwrap_or(&app.id)); // "app.zen_browser.zen" → "zen"
        if !app.wm_class.is_empty() {
            names.push(app.wm_class.as_str());
        }
        let mut extra: Vec<&str> = app.keywords.iter().map(String::as_str).collect();
        if !app.generic_name.is_empty() {
            extra.push(app.generic_name.as_str());
        }
        let s = score(query, &names, &extra);
        if s > best.as_ref().map_or(0, |b| b.0) {
            best = Some((s, app.path, app.name));
        }
    }
    best.map(|(_, p, n)| (p, n))
}

struct Entry {
    names: Vec<String>,
    generic_name: String,
    comment: String,
    keywords: Vec<String>,
    icon: String,
    wm_class: String,
}

/// `[Desktop Entry]` bölümünden adlar (Name, Name[xx]) ve ek eşleşmeler (GenericName, Comment, Keywords, Icon).
/// Gizli, terminal ve uygulama dışı girdiler atlanır.
fn parse_entry(text: &str) -> Option<Entry> {
    let desk = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_uppercase();
    let here = |v: &str| {
        v.split(';')
            .any(|d| !d.is_empty() && desk.split(':').any(|c| c == d.trim().to_uppercase()))
    };
    let mut in_main = false;
    let mut names = vec![];
    let mut generic_name = String::new();
    let mut comment = String::new();
    let mut keywords = vec![];
    let mut icon = String::new();
    let mut wm_class = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = line.split_once('=').filter(|_| in_main) else {
            continue;
        };
        let is_default = !k.contains('[');
        let base = k.split('[').next().unwrap_or(k).trim();
        match base {
            "Type" if v.trim() != "Application" => return None,
            "Hidden" | "NoDisplay" | "Terminal" if v.trim() == "true" => return None,
            "OnlyShowIn" if !here(v) => return None,
            "NotShowIn" if here(v) => return None,
            "Name" => {
                if is_default {
                    names.insert(0, v.trim().to_string());
                } else {
                    names.push(v.trim().to_string());
                }
            }
            "GenericName" if is_default || generic_name.is_empty() => {
                generic_name = v.trim().to_string()
            }
            "Comment" if is_default || comment.is_empty() => comment = v.trim().to_string(),
            "Icon" if is_default => icon = v.trim().to_string(),
            "StartupWMClass" if is_default => wm_class = v.trim().to_string(),
            "Keywords" => keywords.extend(
                v.split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            ),
            _ => {}
        }
    }
    (!names.is_empty()).then_some(Entry {
        names,
        generic_name,
        comment,
        keywords,
        icon,
        wm_class,
    })
}

#[cfg(target_os = "macos")]
fn open_app(name: &str) -> Result<String, String> {
    let resolved = crate::memory::Memory::load().resolve_alias(name);
    let target = resolved.as_deref().unwrap_or(name);
    // `open -a` adı Launch Services'te arar; açıksa uygulamayı öne getirir.
    let ok = Command::new("open")
        .args(["-a", target])
        .status()
        .map_err(|e| e.to_string())?;
    if ok.success() {
        Ok(format!("uygulama açıldı: {target}"))
    } else {
        Err(format!("\"{target}\" adlı uygulama bulunamadı"))
    }
}

#[cfg(windows)]
fn open_app(name: &str) -> Result<String, String> {
    let resolved = crate::memory::Memory::load().resolve_alias(name);
    let target = resolved.as_deref().unwrap_or(name);
    // Başlat menüsü uygulamaları (klasik + mağaza): Get-StartApps adla eşleşeni AppsFolder üzerinden açar.
    let ps = format!(
        "$a = Get-StartApps | Where-Object {{ $_.Name -like '*{}*' }} | Select-Object -First 1; if ($a) {{ Start-Process (\"shell:AppsFolder\\\" + $a.AppID); $a.Name }} else {{ exit 1 }}",
        target.replace('\'', "''")
    );
    let o = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(format!(
            "uygulama açıldı: {}",
            String::from_utf8_lossy(&o.stdout).trim()
        ))
    } else {
        Err(format!("\"{target}\" adlı uygulama bulunamadı"))
    }
}

/// Yerel hızlı yol: "Zen'i aç", "google'ı aç", "open spotify", "indirilenleri aç" gibi tek adımlı açma
/// istekleri modele gitmeden yapılır. Emin olunmayan her şey (birden çok iş, belirsiz ad) `None` döner
/// ve istek ajana gider. Dönen metin kullanıcıya gösterilecek kısa yanıttır.
pub fn quick(text: &str) -> Option<String> {
    let target = open_intent(text)?;
    let cands = candidates(&target);
    if cands.is_empty() {
        return None;
    }
    // 1) Açık pencere varsa hemen KWin ile öne getir, 2) tam adıyla uygulama, 3) bilinen site, 4) klasör, 5) adla başlayan uygulama, 6) adres.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // Kullanıcının hafızaya öğrettiği uygulama takma adları (ör. "hayvan simgeli uygulama" → "Herdr")
        let mem = crate::memory::Memory::load();
        let mut expanded: Vec<String> = Vec::with_capacity(cands.len() + 2);
        for c in &cands {
            if let Some(alias_target) = mem.resolve_alias(c) {
                expanded.push(alias_target);
            }
            expanded.push(c.clone());
        }
        let found: Vec<_> = expanded
            .iter()
            .filter_map(|c| find_desktop(c).map(|(p, n)| (score_of(c, &n, &p), p, n)))
            .collect();
        let wins = crate::focus::read_windows();
        if let Some((_, p, n)) = found.iter().find(|f| f.0 == 100) {
            if let Some(w) = crate::focus::find_window(&wins, n) {
                if crate::focus::activate_window(&w.id).is_ok() {
                    return Some(format!("{n} öne getirildi."));
                }
            }
            return launch_desktop(p, n).ok().map(|_| format!("{n} açıldı."));
        }
        if let Some(r) = cands
            .iter()
            .find_map(|c| site(c))
            .and_then(|u| spawn_opener(u).ok().map(|_| u))
        {
            return Some(format!("{} açıldı.", r.trim_start_matches("https://")));
        }
        if let Some(d) = cands.iter().find_map(|c| folder(c)) {
            return spawn_opener(&d.display().to_string()).ok().map(|_| {
                format!(
                    "{} klasörü açıldı.",
                    d.file_name().unwrap_or_default().to_string_lossy()
                )
            });
        }
        if let Some((_, p, n)) = found.iter().find(|f| f.0 >= 80) {
            if let Some(w) = crate::focus::find_window(&wins, n) {
                if crate::focus::activate_window(&w.id).is_ok() {
                    return Some(format!("{n} öne getirildi."));
                }
            }
            return launch_desktop(p, n).ok().map(|_| format!("{n} açıldı."));
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    if let Some(u) = cands.iter().find_map(|c| site(c)) {
        return spawn_opener(u)
            .ok()
            .map(|_| format!("{} açıldı.", u.trim_start_matches("https://")));
    }
    let url = as_url(&target)?;
    spawn_opener(&url)
        .ok()
        .map(|_| format!("{} açıldı.", url.trim_start_matches("https://")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn score_of(q: &str, name: &str, p: &Path) -> u32 {
    let id = p
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    score(q, &[name, id.rsplit('.').next().unwrap_or(&id)], &[])
}

#[cfg(all(unix, not(target_os = "macos")))]
fn launch_desktop(file: &Path, label: &str) -> Result<String, String> {
    run(Command::new("gio").arg("launch").arg(file))
        .or_else(|_| {
            let id = file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            run(Command::new("gtk-launch").arg(id))
        })
        .map(|_| label.to_string())
}

/// Sözden açılacak hedef: Türkçe "<hedef> aç / açar mısın / başlat", İngilizce "open/launch <hedef>".
/// Bağlaç veya virgül varsa (birden çok iş) ya da hedef uzunsa hızlı yol kullanılmaz.
pub fn open_intent(text: &str) -> Option<String> {
    let t = text
        .trim()
        .trim_end_matches(['.', '!', '?', ' ', '。', '！', '？', '؟'])
        .to_lowercase();
    if t.contains([',', ';', '，', '、', '،']) {
        return None;
    }
    // Boşluksuz diller: "打开YouTube", "YouTubeを開いて(ください)".
    for p in ["打开", "打開"] {
        if let Some(rest) = t.strip_prefix(p) {
            return (!rest.trim().is_empty() && !rest.contains(['和', '然']))
                .then(|| rest.trim().to_string());
        }
    }
    for suf in ["を開いてください", "を開いて", "を起動して"] {
        if let Some(rest) = t.strip_suffix(suf) {
            return (!rest.trim().is_empty() && !rest.contains(['と', 'て']))
                .then(|| rest.trim().to_string());
        }
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    const JOIN: &[&str] = &[
        "ve",
        "sonra",
        "ardından",
        "and",
        "then",
        "da",
        "de",
        "ile",
        "und",
        "dann",
        "y",
        "luego",
        "et",
        "puis",
        "e",
        "poi",
        "en",
        "i",
        "и",
        "потом",
        "затем",
        "і",
        "و",
        "ثم",
    ];
    if words.len() < 2 || words.len() > 6 || words.iter().any(|w| JOIN.contains(w)) {
        return None;
    }
    const TAILS: &[&[&str]] = &[
        &["açar", "mısın"],
        &["açabilir", "misin"],
        &["aç", "lütfen"],
        &["lütfen", "aç"],
        &["aç"],
        &["açsana"],
        &["başlat"],
        &["çalıştır"],
        &["열어줘"],
        &["열어"],
        &["실행해줘"],
    ];
    // Fiil başta: en, de, es, fr, it, pt, nl, pl, ru, uk, ar.
    const HEADS: &[&str] = &[
        "open",
        "launch",
        "start",
        "öffne",
        "starte",
        "abre",
        "abra",
        "ouvre",
        "lance",
        "apri",
        "avvia",
        "otwórz",
        "uruchom",
        "открой",
        "запусти",
        "відкрий",
        "افتح",
        "شغل",
    ];
    let target = if HEADS.contains(&words[0]) {
        words[1..].join(" ")
    } else {
        let tail = TAILS
            .iter()
            .find(|tl| words.len() > tl.len() && words.ends_with(tl))?;
        words[..words.len() - tail.len()].join(" ")
    };
    (!target.is_empty() && target.split_whitespace().count() <= 4).then_some(target)
}

/// Türkçe ek: "zen'i" → "zen"; kesme yoksa son kelimeden belirtme eki denenir ("discordu" → "discord").
/// "klasörünü/uygulamasını" gibi tamlayıcılar atılır.
fn candidates(target: &str) -> Vec<String> {
    const NOUNS: &[&str] = &[
        "uygulamasını",
        "uygulamasini",
        "uygulaması",
        "programını",
        "klasörünü",
        "klasörü",
        "sitesini",
        "sitesi",
        "app",
        "folder",
    ];
    let mut words: Vec<&str> = target.split_whitespace().collect();
    if words.len() > 1 && NOUNS.contains(words.last().unwrap()) {
        words.pop();
    }
    let mut out = vec![];
    if let Some((head, rest)) = words.join(" ").split_once(['\'', '’']) {
        // "youtube'da kedi videosu": kesmeden sonra başka kelime var, hedef tek şey değil → ajana.
        if !rest.contains(char::is_whitespace) {
            out.push(head.to_string());
        }
        return out;
    }
    let joined = words.join(" ");
    out.push(joined.clone());
    let last = words.last().copied().unwrap_or("");
    for suf in [
        "nı", "ni", "nu", "nü", "yı", "yi", "yu", "yü", "ı", "i", "u", "ü", "leri", "ları",
    ] {
        if let Some(stem) = last.strip_suffix(suf).filter(|s| s.chars().count() >= 2) {
            let mut w = words.clone();
            w.pop();
            w.push(stem);
            out.push(w.join(" "));
        }
    }
    out
}

/// Sık söylenen siteler: uygulaması kurulu değilse adres açılır.
fn site(name: &str) -> Option<&'static str> {
    let f = fold(name);
    site_exact(&f).or_else(|| {
        // Whisper yazım hatası ("goggle", "yotube"): uzun site adlarında 1-2 harf farkı tolere edilir.
        const FUZZY: &[&str] = &[
            "google",
            "youtube",
            "github",
            "instagram",
            "reddit",
            "chatgpt",
            "whatsapp",
            "netflix",
            "twitch",
        ];
        FUZZY
            .iter()
            .find(|k| f.len() >= 5 && edits(&f, k) <= if k.len() >= 7 { 2 } else { 1 })
            .and_then(|k| site_exact(k))
    })
}

/// Levenshtein uzaklığı (kısa kelimeler için).
pub fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + (ca != cb) as usize)
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

fn site_exact(f: &str) -> Option<&'static str> {
    Some(match f {
        "google" | "гугл" | "جوجل" | "구글" | "グーグル" | "谷歌" => {
            "https://www.google.com"
        }
        "youtube" | "ютуб" | "يوتيوب" | "유튜브" | "ユーチューブ" | "油管" => {
            "https://www.youtube.com"
        }
        "gmail" | "eposta" | "mail" => "https://mail.google.com",
        "github" => "https://github.com",
        "twitter" | "x" => "https://x.com",
        "instagram" => "https://www.instagram.com",
        "reddit" => "https://www.reddit.com",
        "chatgpt" => "https://chatgpt.com",
        "whatsapp" => "https://web.whatsapp.com",
        "netflix" => "https://www.netflix.com",
        "twitch" => "https://www.twitch.tv",
        "haritalar" | "googlemaps" | "maps" => "https://maps.google.com",
        "ceviri" | "googletranslate" | "translate" => "https://translate.google.com",
        _ => return None,
    })
}

/// Kullanıcı klasörleri ("indirilenler", "belgeler"...): XDG adı, yoksa ev dizinindeki İngilizce ad.
#[cfg(all(unix, not(target_os = "macos")))]
fn folder(name: &str) -> Option<PathBuf> {
    let (xdg, en) = match fold(name).as_str() {
        "indirilenler" | "indirilen" | "downloads" | "telechargements" | "descargas"
        | "scaricati" | "загрузки" => ("DOWNLOAD", "Downloads"),
        "belgeler" | "belgelerim" | "documents" | "dokumente" | "documentos" | "documenti"
        | "документы" => ("DOCUMENTS", "Documents"),
        "resimler"
        | "resimlerim"
        | "pictures"
        | "bilder"
        | "images"
        | "imagenes"
        | "immagini"
        | "изображения" => ("PICTURES", "Pictures"),
        "muzik" | "muzikler" | "music" | "musik" | "musique" | "musica" | "музыка" => {
            ("MUSIC", "Music")
        }
        "videolar" | "videos" | "видео" => ("VIDEOS", "Videos"),
        "masaustu"
        | "desktop"
        | "schreibtisch"
        | "bureau"
        | "escritorio"
        | "scrivania"
        | "рабочийстол" => ("DESKTOP", "Desktop"),
        "ev" | "evklasoru" | "home" | "inicio" | "дом" => {
            return std::env::var_os("HOME").map(PathBuf::from)
        }
        _ => return None,
    };
    let out = Command::new("xdg-user-dir").arg(xdg).output().ok();
    let p = out
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.is_dir() && p.as_os_str().len() > 1)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(en)))?;
    p.is_dir().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hizli_yol_niyeti() {
        assert_eq!(
            open_intent("Zen Browser'ı aç").as_deref(),
            Some("zen browser'ı")
        );
        assert_eq!(
            open_intent("discordu açar mısın?").as_deref(),
            Some("discordu")
        );
        assert_eq!(open_intent("open Spotify").as_deref(), Some("spotify"));
        assert_eq!(open_intent("Google'ı aç.").as_deref(), Some("google'ı"));
        assert_eq!(
            open_intent("Discord'u aç ve Ali'ye yaz"),
            None,
            "birden çok iş ajana gider"
        );
        assert_eq!(open_intent("Discord'u aç, Ali'ye yaz"), None);
        assert_eq!(open_intent("aç"), None);
        assert_eq!(open_intent("bana bugünün haberlerini anlat"), None);
        assert_eq!(
            open_intent("youtube'da kedi videosu aç"),
            Some("youtube'da kedi videosu".into())
        );
        assert_eq!(open_intent("Öffne Spotify").as_deref(), Some("spotify"));
        assert_eq!(
            open_intent("Abre YouTube, por favor"),
            None,
            "virgül: ajana"
        );
        assert_eq!(open_intent("Открой Telegram").as_deref(), Some("telegram"));
        assert_eq!(open_intent("افتح يوتيوب").as_deref(), Some("يوتيوب"));
        assert_eq!(open_intent("打开YouTube").as_deref(), Some("youtube"));
        assert_eq!(
            open_intent("YouTubeを開いてください").as_deref(),
            Some("youtube")
        );
        assert_eq!(open_intent("유튜브 열어줘").as_deref(), Some("유튜브"));
        assert_eq!(open_intent("Öffne Spotify und spiel Musik"), None, "iki iş");
    }

    #[test]
    fn turkce_ek_ayiklanir() {
        assert_eq!(candidates("zen browser'ı"), ["zen browser"]);
        assert!(
            candidates("youtube'da kedi videosu").is_empty(),
            "arama içeren istek ajana gider"
        );
        assert!(candidates("dolphin'de belgeler klasörünü").is_empty());
        assert!(candidates("discordu").contains(&"discord".to_string()));
        assert!(candidates("spotifyı").contains(&"spotify".to_string()));
        assert!(candidates("indirilenler klasörünü").contains(&"indirilenler".to_string()));
        assert_eq!(site("Google"), Some("https://www.google.com"));
        assert_eq!(
            site("Goggle"),
            Some("https://www.google.com"),
            "Whisper yazım hatası"
        );
        assert_eq!(site("yotubeu"), Some("https://www.youtube.com"));
        assert_eq!(site("gogle"), Some("https://www.google.com"));
        assert_eq!(site("good"), None, "kısa ve uzak kelime eşleşmez");
        assert_eq!(site("redis"), None);
        assert_eq!(site("يوتيوب"), Some("https://www.youtube.com"));
        assert_eq!(site("Ютуб"), Some("https://www.youtube.com"));
    }

    #[test]
    fn adres_ayirt_edilir() {
        assert_eq!(
            as_url("youtube.com").as_deref(),
            Some("https://youtube.com")
        );
        assert_eq!(
            as_url("github.com/a/b").as_deref(),
            Some("https://github.com/a/b")
        );
        assert_eq!(as_url("http://x.io").as_deref(), Some("http://x.io"));
        assert_eq!(
            as_url("spotify:search:Tanerman").as_deref(),
            Some("spotify:search:Tanerman")
        );
        assert_eq!(as_url("Zen Browser"), None);
        assert_eq!(as_url("discord"), None);
        assert_eq!(as_url("dosya.1"), None);
    }

    #[test]
    fn uygulama_puani() {
        assert_eq!(score("zen", &["Zen Browser", "zen"], &[]), 100);
        assert_eq!(score("zen browser", &["Zen Browser"], &[]), 100);
        assert_eq!(
            score("Dosya Yöneticisi", &["Dolphin"], &["Dosya Yöneticisi"]),
            40
        );
        assert_eq!(score("spotify", &["Spotify"], &[]), 100);
        assert_eq!(score("x", &["X"], &[]), 0, "tek harf eşleşmez");
        assert_eq!(fold("İnternet Tarayıcısı"), "internettarayicisi");
    }

    #[test]
    fn calistirilabilir_dosya_acilmaz() {
        let d = std::env::temp_dir().join(format!("vyra-launch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("kur.sh");
        std::fs::write(&f, "echo x").unwrap();
        assert!(open(&f.display().to_string()).is_err());
        assert!(!runnable(&d), "klasör açılabilir");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn masaustu_girdisi() {
        let e = parse_entry("[Desktop Entry]\nType=Application\nName=Zen Browser\nName[tr]=Zen Tarayıcı\nKeywords=web;browser;\nExec=zen %u\n[Desktop Action new]\nName=Yeni pencere\n").unwrap();
        assert_eq!(e.names, ["Zen Browser", "Zen Tarayıcı"]);
        assert_eq!(e.keywords, ["web", "browser"]);
        assert_eq!(
            score("herder", &["Herdr"], &[]),
            55,
            "yakın yazım (Whisper kayması)"
        );
        assert!(
            parse_entry("[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n").is_none()
        );
        assert!(parse_entry("[Desktop Entry]\nType=Link\nName=X\n").is_none());
    }
}
