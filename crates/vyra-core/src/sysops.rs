//! Güvenli işletim sistemi işlemleri: güç yönetimi (onay kapılı), uygulama/dock keşfi,
//! hızlı dosya bulma, sistem durumu (RAM/disk/GPU/uptime), uygulama kapatma ve parlaklık.
use crate::launch::{edits, fold};
use crate::machine;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Güç işlemleri (`shutdown`, `reboot`, `sleep`, `lock`).
/// `shutdown` ve `reboot` burada **çalışmaz**: yalnız kullanıcının onayını bekleyen bir istek yazılır
/// ([`crate::confirm`]); işlemi uygulama, kullanıcı karta tıkladıktan sonra [`power_execute`] ile yapar.
pub fn power(action: &str) -> Result<String, String> {
    let act = action.trim().to_lowercase();
    match act.as_str() {
        "shutdown" | "poweroff" | "kapat" => request_power("poweroff"),
        "reboot" | "restart" | "yeniden_baslat" => request_power("reboot"),
        "sleep" | "suspend" | "uyku" => {
            spawn_delayed_power("suspend")?;
            Ok("Bilgisayar uyku moduna alınıyor.".into())
        }
        "lock" | "kilitle" => {
            #[cfg(target_os = "linux")]
            {
                let st = Command::new("loginctl")
                    .arg("lock-session")
                    .status()
                    .map_err(|e| format!("loginctl çalıştırılamadı: {e}"))?;
                if st.success() {
                    Ok("Ekran kilitlendi.".into())
                } else {
                    Err("oturum kilitlenemedi".into())
                }
            }
            #[cfg(target_os = "macos")]
            {
                let _ = Command::new("pmset").arg("displaysleepnow").spawn();
                Ok("Ekran kilitlendi.".into())
            }
            #[cfg(windows)]
            {
                let _ = Command::new("rundll32.exe")
                    .args(["user32.dll,LockWorkStation"])
                    .spawn();
                Ok("Ekran kilitlendi.".into())
            }
        }
        other => Err(format!("bilinmeyen güç işlemi: {other}")),
    }
}

fn request_power(kind: &str) -> Result<String, String> {
    crate::confirm::request(kind)?;
    Ok(format!(
        "ONAY BEKLENİYOR: Kullanıcının ekranında onay kartı açıldı. Onayı yalnız kullanıcı kartı tıklayarak verebilir; sen onaylayamazsın. Kullanıcıya kartı onaylamasını ya da reddetmesini söyle ve bekle ({} sn).",
        crate::confirm::TTL_SECS
    ))
}

/// Kullanıcı onay kartını onayladıktan sonra uygulama tarafından çağrılır (MCP'den erişilemez).
pub fn power_execute(kind: &str) -> Result<String, String> {
    match kind {
        "poweroff" => spawn_delayed_power("poweroff").map(|_| "Bilgisayar kapatılıyor.".into()),
        "reboot" => {
            spawn_delayed_power("reboot").map(|_| "Bilgisayar yeniden başlatılıyor.".into())
        }
        other => Err(format!("geçersiz güç komutu: {other}")),
    }
}

fn spawn_delayed_power(kind: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let sub = match kind {
            "poweroff" => "poweroff",
            "reboot" => "reboot",
            "suspend" => "suspend",
            _ => return Err("geçersiz güç komutu".into()),
        };
        // 1 sn gecikme: MCP yanıtı ve panel mesajı kullanıcıya ulaşsın, ardından sistem komutu çalışsın.
        Command::new("sh")
            .args(["-c", &format!("sleep 1 && systemctl {sub}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("systemctl {sub} başlatılamadı: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let script = match kind {
            "poweroff" => "tell application \"System Events\" to shut down",
            "reboot" => "tell application \"System Events\" to restart",
            "suspend" => "tell application \"System Events\" to sleep",
            _ => return Err("geçersiz güç komutu".into()),
        };
        Command::new("osascript")
            .args(["-e", script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let args: &[&str] = match kind {
            "poweroff" => &["/s", "/t", "2"],
            "reboot" => &["/r", "/t", "2"],
            "suspend" => {
                return Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            _ => return Err("geçersiz güç komutu".into()),
        };
        Command::new("shutdown")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Dock, kurulu uygulamalar ve açık pencereleri arar/listeler (yakın yazım eşleşmesi destekli).
pub fn list_apps(query: Option<&str>) -> String {
    let p = machine::profile();
    let q_raw = query.map(str::trim).filter(|s| !s.is_empty());
    let fq = q_raw.map(fold).filter(|s| !s.is_empty());
    let want_dock_only = fq
        .as_deref()
        .is_some_and(|q| matches!(q, "dock" | "gorevcubugu" | "panel" | "sabit"));

    let mut lines = Vec::new();
    if !p.dock.is_empty() && (fq.is_none() || want_dock_only) {
        lines.push("Dock (soldan sağa):".to_string());
        for d in &p.dock {
            let note = if d.comment.is_empty() {
                String::new()
            } else {
                format!(" — {}", d.comment)
            };
            lines.push(format!("  {}. {}{note}", d.index, d.name));
        }
    }

    if want_dock_only {
        return if lines.is_empty() {
            "Dock yapılandırması bulunamadı.".into()
        } else {
            lines.join("\n")
        };
    }

    let mut scored: Vec<(u32, String)> = Vec::new();
    for a in &p.apps {
        if fold(&a.name).contains("vyra") {
            continue;
        }
        let s = if let Some(ref q) = fq {
            let fn_name = fold(&a.name);
            let f_id = fold(&a.id);
            let f_comm = fold(&a.comment);
            let f_gen = fold(&a.generic_name);
            let f_icon = fold(&a.icon);
            let f_kw: Vec<String> = a.keywords.iter().map(|k| fold(k)).collect();
            if fn_name == *q || f_id == *q {
                100
            } else if fn_name.starts_with(q) || f_id.starts_with(q) {
                85
            } else if fn_name.contains(q) || f_id.contains(q) || f_icon.contains(q) {
                70
            } else if f_comm.contains(q) || f_gen.contains(q) || f_kw.iter().any(|k| k.contains(q))
            {
                55
            } else if q.len() >= 4 && fn_name.len() >= 4 {
                let d = edits(q, &fn_name);
                if d <= if fn_name.len() >= 7 { 2 } else { 1 } {
                    50
                } else {
                    0
                }
            } else {
                0
            }
        } else if a.user_local {
            80
        } else {
            40
        };
        if s > 0 {
            let note = if !a.comment.is_empty() {
                format!(" — {}", a.comment.chars().take(60).collect::<String>())
            } else if !a.generic_name.is_empty() {
                format!(" — {}", a.generic_name)
            } else {
                String::new()
            };
            let tag = if a.user_local { " [kullanıcı]" } else { "" };
            scored.push((s, format!("  - {} ({}){tag}{note}", a.name, a.id)));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.dedup_by(|a, b| a.1 == b.1);
    if !scored.is_empty() {
        lines.push(if let Some(q) = q_raw {
            format!("\"{q}\" ile eşleşen kurulu uygulamalar:")
        } else {
            "Kurulu uygulamalar (öne çıkanlar):".into()
        });
        for (_, line) in scored.into_iter().take(25) {
            lines.push(line);
        }
    }

    if lines.is_empty() {
        format!(
            "\"{}\" için eşleşen uygulama bulunamadı.",
            q_raw.unwrap_or("")
        )
    } else {
        lines.join("\n")
    }
}

/// Ev dizininde veya belirtilen klasörde dosya/klasör arar (en çok 4 düzey derinlik, 25 sonuç).
pub fn find_file(query: &str, dir: Option<&str>) -> Result<String, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("aranacak dosya/klasör adı boş".into());
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or("HOME dizini bulunamadı")?;
    let root = match dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) if d.starts_with("~/") => home.join(&d[2..]),
        Some("~") => home.clone(),
        Some(d) => PathBuf::from(d),
        None => home.clone(),
    };
    if !root.is_dir() {
        return Err(format!("klasör bulunamadı: {}", root.display()));
    }
    let fq = fold(q);
    let q_low = q.to_lowercase();
    let mut hits = Vec::new();
    walk_find(&root, 0, 4, &fq, &q_low, &mut hits);
    if hits.is_empty() {
        Ok(format!("\"{q}\" ({} içinde) bulunamadı.", root.display()))
    } else {
        Ok(hits.join("\n"))
    }
}

fn walk_find(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    fq: &str,
    q_low: &str,
    hits: &mut Vec<String>,
) {
    const SKIP: &[&str] = &[
        ".git",
        "node_modules",
        "target",
        ".cache",
        ".cargo",
        ".rustup",
        ".local",
        ".mozilla",
        ".zen",
        ".config",
        "venv",
        ".venv",
        "__pycache__",
        "Trash",
    ];
    if depth > max_depth || hits.len() >= 25 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if hits.len() >= 25 {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if depth > 0 && (name.starts_with('.') || SKIP.contains(&name.as_str())) {
            continue;
        }
        if depth == 0 && SKIP.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        let is_dir = path.is_dir();
        let matched =
            name.to_lowercase().contains(q_low) || (!fq.is_empty() && fold(&name).contains(fq));
        if matched {
            let tag = if is_dir { "[klasör]" } else { "[dosya]" };
            hits.push(format!("{tag} {}", path.display()));
        }
        if is_dir && !entry.file_type().is_ok_and(|t| t.is_symlink()) {
            walk_find(&path, depth + 1, max_depth, fq, q_low, hits);
        }
    }
}

/// Sistem durumu özeti: işletim sistemi, çalışma süresi, RAM, disk, GPU ve dock.
pub fn system_info() -> String {
    let p = machine::profile();
    let mut out = vec![format!("Sistem: {} · {} ({})", p.os, p.desktop, p.session)];

    #[cfg(target_os = "linux")]
    {
        if let Ok(up) = std::fs::read_to_string("/proc/uptime") {
            if let Some(secs) = up
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
            {
                let mins = (secs / 60.0) as u64;
                out.push(format!(
                    "Çalışma süresi: {} saat {} dk",
                    mins / 60,
                    mins % 60
                ));
            }
        }
        if let Ok(mem) = std::fs::read_to_string("/proc/meminfo") {
            let mut total_kb = 0u64;
            let mut avail_kb = 0u64;
            for line in mem.lines() {
                if let Some(v) = line.strip_prefix("MemTotal:") {
                    total_kb = v
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                } else if let Some(v) = line.strip_prefix("MemAvailable:") {
                    avail_kb = v
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
            }
            if total_kb > 0 {
                let used_gb = total_kb.saturating_sub(avail_kb) as f64 / 1_048_576.0;
                let total_gb = total_kb as f64 / 1_048_576.0;
                out.push(format!("RAM: {used_gb:.1} / {total_gb:.1} GB"));
            }
        }
        if let Ok(df) = Command::new("df")
            .args(["-h", "--output=avail,size,pcent", "/"])
            .output()
        {
            if df.status.success() {
                if let Some(line) = String::from_utf8_lossy(&df.stdout).lines().nth(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 3 {
                        out.push(format!(
                            "Disk (/): {} boş / {} toplam ({} dolu)",
                            cols[0], cols[1], cols[2]
                        ));
                    }
                }
            }
        }
        if let Ok(nv) = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu",
                "--format=csv,noheader",
            ])
            .output()
        {
            if nv.status.success() {
                let s = String::from_utf8_lossy(&nv.stdout).trim().to_string();
                if !s.is_empty() {
                    out.push(format!("GPU: {s}"));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = Command::new("sysctl").args(["-n", "hw.memsize"]).output() {
            if let Ok(bytes) = String::from_utf8_lossy(&o.stdout).trim().parse::<u64>() {
                out.push(format!(
                    "RAM: {:.1} GB toplam",
                    bytes as f64 / 1_073_741_824.0
                ));
            }
        }
        if let Ok(df) = Command::new("df").args(["-h", "/"]).output() {
            if let Some(line) = String::from_utf8_lossy(&df.stdout).lines().nth(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 5 {
                    out.push(format!(
                        "Disk (/): {} boş / {} toplam ({} dolu)",
                        cols[3], cols[1], cols[4]
                    ));
                }
            }
        }
    }
    #[cfg(windows)]
    {
        let ps = "$os = Get-CimInstance Win32_OperatingSystem; $u = [math]::Round(($os.TotalVisibleMemorySize - $os.FreePhysicalMemory)/1MB,1); $t = [math]::Round($os.TotalVisibleMemorySize/1MB,1); $d = Get-PSDrive C; $f = [math]::Round($d.Free/1GB,1); Write-Output \"RAM: $u / $t GB`nDisk (C:): $f GB boş\"";
        if let Ok(o) = Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .output()
        {
            if o.status.success() {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
    }
    if let Some(b) = &p.default_browser {
        out.push(format!("Varsayılan tarayıcı: {b}"));
    }
    out.join("\n")
}

/// Sistem kritik süreçlerinin yanlışlıkla kapatılmasını önleyen koruma listesi.
/// Kısa adlar (≤4 harf) yalnız tam eşleşmede, uzun adlar önek eşleşmesinde korunur
/// (`systemd-logind`, `kwin_wayland`); böylece `flameshot` gibi zararsız adlar yanlışlıkla engellenmez.
pub fn is_protected_process(name: &str) -> bool {
    let f = fold(name);
    const PROTECTED: &[&str] = &[
        "init",
        "systemd",
        "kwin",
        "kwinwayland",
        "plasmashell",
        "ksmserver",
        "kglobalaccel",
        "dbus",
        "dbusdaemon",
        "pipewire",
        "wireplumber",
        "networkmanager",
        "sddm",
        "sshd",
        "login",
        "ydotoold",
        "vyra",
        "vyraapp",
        "vyramcp",
        "claude",
        "bash",
        "zsh",
        "fish",
        "sh",
        "xwayland",
        "hyprland",
        "gnomeshell",
        "finder",
        "dock",
        "windowserver",
        "systemuiserver",
        "loginwindow",
        "explorer",
        "dwm",
        "csrss",
        "lsass",
        "svchost",
        "winlogon",
        "services",
        "smss",
    ];
    f.len() < 3
        || PROTECTED
            .iter()
            .any(|p| f == *p || (p.len() > 4 && f.starts_with(p)))
}

/// Çalışan bir sürecin kapatma kararı için gereken bilgisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    /// Çekirdeğin bildirdiği kısa ad (`/proc/<pid>/comm`, en çok 15 karakter).
    pub comm: String,
    /// Çalıştırılabilir dosyanın adı (`/proc/<pid>/exe`); okunamazsa boş.
    pub exe: String,
}

/// `target` ile **tam adı** eşleşen süreçleri seçer. `pkill -f` gibi komut satırı/regex eşlemesi yok:
/// `cla.de` ya da `-9` hiçbir şeyi eşleştirmez. Korumayı hedefin kendisine değil, gerçekten eşleşen
/// süreç adlarına uygular; eşleşenlerden biri korumalıysa hiçbiri kapatılmaz. `own` kendi
/// süreç/üst süreç numaralarıdır, asla seçilmez.
pub fn select_kill_targets(
    procs: &[ProcInfo],
    target: &str,
    own: &[u32],
) -> Result<Vec<u32>, String> {
    let t = fold(target);
    if t.len() < 3 || is_protected_process(target) {
        return Err(format!(
            "REDDEDİLDİ: \"{}\" korumalı sistem/Vyra sürecidir ya da ad çok kısa.",
            target.trim()
        ));
    }
    let matched: Vec<&ProcInfo> = procs
        .iter()
        .filter(|p| !own.contains(&p.pid))
        .filter(|p| {
            let comm = fold(&p.comm);
            comm == t
                || fold(&p.exe) == t
                // çekirdek adı 15 karakterde kesilir (`chromium-browse`)
                || (p.comm.chars().count() >= 15 && !comm.is_empty() && t.starts_with(&comm))
        })
        .collect();
    if matched.is_empty() {
        return Err(format!(
            "\"{}\" adında çalışan kullanıcı uygulaması bulunamadı",
            target.trim()
        ));
    }
    if let Some(p) = matched
        .iter()
        .find(|p| is_protected_process(&p.comm) || is_protected_process(&p.exe))
    {
        return Err(format!(
            "REDDEDİLDİ: eşleşen \"{}\" korumalı bir süreçtir.",
            p.comm
        ));
    }
    Ok(matched.iter().map(|p| p.pid).collect())
}

/// Kullanıcının kendi süreçleri (`/proc`, yalnız Linux).
#[cfg(target_os = "linux")]
fn list_user_processes() -> Vec<ProcInfo> {
    use std::os::unix::fs::MetadataExt;
    let Ok(me) = std::fs::metadata("/proc/self").map(|m| m.uid()) else {
        return Vec::new();
    };
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.filter_map(|e| e.ok())
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let path = e.path();
            if std::fs::metadata(&path).ok()?.uid() != me {
                return None;
            }
            let comm = std::fs::read_to_string(path.join("comm"))
                .ok()?
                .trim()
                .to_string();
            let exe = std::fs::read_link(path.join("exe"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default();
            Some(ProcInfo { pid, comm, exe })
        })
        .collect()
}

/// macOS: uygulama adı betiğe **gömülmez**, `argv` ile geçer (kaçış/enjeksiyon yok).
pub fn macos_quit_args(app: &str) -> Vec<String> {
    [
        "-e",
        "on run argv",
        "-e",
        "tell application (item 1 of argv) to quit",
        "-e",
        "end run",
        "--",
        app,
    ]
    .map(String::from)
    .to_vec()
}

/// Windows: hedef betiğe **gömülmez**, `VYRA_TARGET` ortam değişkeniyle geçer ve tam ad eşleşir
/// (`-like` joker karakteri yok).
pub const WINDOWS_KILL_SCRIPT: &str =
    "Get-Process | Where-Object { $_.ProcessName -eq $env:VYRA_TARGET } | Stop-Process";

/// Bir kullanıcı uygulamasını güvenli biçimde kapatır (önce nazikçe pencere kapatma, olmazsa süreç sonlandırma).
pub fn kill_app(target: &str) -> Result<String, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("kapatılacak uygulama adı boş".into());
    }
    if is_protected_process(t) {
        return Err(format!(
            "REDDEDİLDİ: \"{t}\" korumalı sistem/Vyra sürecidir, kapatılamaz."
        ));
    }
    // 1) Önce KWin ile nazik pencere kapatma (veri kaybı olmasın).
    if let Ok(msg) = crate::focus::window_action(t, "close", None) {
        return Ok(msg);
    }
    // 2) Pencere bulunamadıysa kullanıcının kendi sürecine SIGTERM gönder.
    #[cfg(target_os = "macos")]
    {
        let st = Command::new("osascript")
            .args(macos_quit_args(t))
            .status()
            .map_err(|e| e.to_string())?;
        return if st.success() {
            Ok(format!("\"{t}\" kapatıldı."))
        } else {
            Err(format!("\"{t}\" kapatılamadı"))
        };
    }
    #[cfg(target_os = "linux")]
    {
        let own = [std::process::id(), std::os::unix::process::parent_id()];
        let pids = select_kill_targets(&list_user_processes(), t, &own)?;
        let st = Command::new("kill")
            .args(["-TERM", "--"])
            .args(pids.iter().map(u32::to_string))
            .status()
            .map_err(|e| format!("kill çalıştırılamadı: {e}"))?;
        if st.success() {
            Ok(format!("\"{t}\" kapatıldı."))
        } else {
            Err(format!("\"{t}\" kapatılamadı"))
        }
    }
    #[cfg(windows)]
    {
        let st = Command::new("powershell")
            .args(["-NoProfile", "-Command", WINDOWS_KILL_SCRIPT])
            .env("VYRA_TARGET", t)
            .status()
            .map_err(|e| e.to_string())?;
        if st.success() {
            Ok(format!("\"{t}\" kapatıldı."))
        } else {
            Err(format!("\"{t}\" kapatılamadı"))
        }
    }
}

/// Ekran parlaklığını yüzde olarak ayarlar (brightnessctl varsa).
pub fn brightness(percent: u32) -> Result<String, String> {
    let pct = percent.clamp(5, 100);
    #[cfg(target_os = "linux")]
    {
        let out = Command::new("brightnessctl")
            .args(["set", &format!("{pct}%")])
            .output()
            .map_err(|_| {
                "brightnessctl kurulu değil (masaüstü monitörlerde DDC gerekir)".to_string()
            })?;
        if out.status.success() {
            Ok(format!("Parlaklık %{pct} yapıldı."))
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pct;
        Err("bu platformda parlaklık komutu desteklenmiyor".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, comm: &str, exe: &str) -> ProcInfo {
        ProcInfo {
            pid,
            comm: comm.into(),
            exe: exe.into(),
        }
    }

    #[test]
    fn kill_yalniz_tam_ad_eslesir_regex_ve_secenek_yok() {
        let procs = [
            proc(10, "spotify", "spotify"),
            proc(11, "claude", "claude"),
            proc(12, "vyra-app", "vyra-app"),
            proc(13, "Discord", "Discord"),
            proc(14, "flameshot", "flameshot"),
            proc(15, "chromium-browse", "chromium"),
        ];
        // `cla.de` ve `vy.a` regex olarak claude/vyra'yı vururdu: artık hiçbir şey eşleşmez.
        for t in [
            "cla.de", "vy.a", ".*.*abc", "[a-z]{3}", "-9", "-u root", "spot",
        ] {
            assert!(select_kill_targets(&procs, t, &[]).is_err(), "{t}");
        }
        assert_eq!(select_kill_targets(&procs, "Spotify", &[]), Ok(vec![10]));
        assert_eq!(select_kill_targets(&procs, "discord", &[]), Ok(vec![13]));
        // `sh` içeren zararsız adlar artık yanlışlıkla engellenmez
        assert_eq!(select_kill_targets(&procs, "flameshot", &[]), Ok(vec![14]));
        // 15 karakterde kesilmiş çekirdek adı
        assert_eq!(
            select_kill_targets(&procs, "chromium-browser", &[]),
            Ok(vec![15])
        );
        // korumalı süreçler ve kendi süreçlerimiz
        assert!(select_kill_targets(&procs, "claude", &[]).is_err());
        assert!(select_kill_targets(&procs, "vyra-app", &[]).is_err());
        assert!(select_kill_targets(&procs, "spotify", &[10]).is_err());
    }

    #[test]
    fn kill_eslesen_surec_korumaliysa_hicbiri_kapanmaz() {
        // exe adı korumalı (örn. bir betik `bash`'e yönlenmiş), comm zararsız görünüyor
        let procs = [
            proc(20, "myscript", "bash"),
            proc(21, "myscript", "myscript"),
        ];
        assert!(select_kill_targets(&procs, "myscript", &[]).is_err());
    }

    #[test]
    fn korumali_liste_oneke_gore_calisir() {
        assert!(is_protected_process("systemd-logind"));
        assert!(is_protected_process("kwin_wayland"));
        assert!(is_protected_process("sh"));
        assert!(!is_protected_process("flameshot"));
        assert!(!is_protected_process("docker")); // `dock` kısa ad: yalnız tam eşleşme
    }

    #[test]
    fn betiklere_kullanici_metni_gomulmez() {
        let evil = "x\" to quit\ndo shell script \"rm -rf ~\" --";
        let args = macos_quit_args(evil);
        // kullanıcı metni yalnız son argüman; betik gövdesi (-e parçaları) sabit
        assert_eq!(args.last().map(String::as_str), Some(evil));
        let body: String = args[..args.len() - 2].join(" ");
        assert!(!body.contains("rm -rf") && !body.contains(evil));
        assert!(!WINDOWS_KILL_SCRIPT.contains('\'') && !WINDOWS_KILL_SCRIPT.contains("-like"));
    }

    #[test]
    fn guc_turleri_ve_korumali_surecler() {
        // Güç işlemi yalnız bilinen iki türle çalışır; test gerçek kapatmayı asla tetiklemez.
        assert!(power_execute("rm -rf /").is_err());
        assert!(power_execute("suspend").is_err());
        // Korumalı süreçler kapatılamaz:
        assert!(is_protected_process("systemd"));
        assert!(is_protected_process("kwin_wayland"));
        assert!(is_protected_process("vyra-app"));
        assert!(is_protected_process("claude"));
        assert!(!is_protected_process("spotify"));
        assert!(!is_protected_process("herdr"));
    }
}
