//! Güvenli işletim sistemi işlemleri: güç yönetimi (onay kapılı), uygulama/dock keşfi,
//! hızlı dosya bulma, sistem durumu (RAM/disk/GPU/uptime), uygulama kapatma ve parlaklık.
use crate::launch::{edits, fold};
use crate::machine;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Güç işlemleri (`shutdown`, `reboot`, `sleep`, `lock`).
/// `shutdown` ve `reboot` için `confirmed == true` donanım/araç düzeyinde zorunludur!
pub fn power(action: &str, confirmed: bool) -> Result<String, String> {
    let act = action.trim().to_lowercase();
    match act.as_str() {
        "shutdown" | "poweroff" | "kapat" => {
            if !confirmed {
                return Err(
                    "ONAY GEREKİYOR: Bilgisayarı tamamen kapatmadan önce kullanıcıdan açık onay al. Kullanıcı onayladıysa `system(action=\"shutdown\", confirmed=true)` çağır."
                        .into(),
                );
            }
            spawn_delayed_power("poweroff")?;
            Ok("Bilgisayar kapatılıyor.".into())
        }
        "reboot" | "restart" | "yeniden_baslat" => {
            if !confirmed {
                return Err(
                    "ONAY GEREKİYOR: Bilgisayarı yeniden başlatmadan önce kullanıcıdan açık onay al. Kullanıcı onayladıysa `system(action=\"reboot\", confirmed=true)` çağır."
                        .into(),
                );
            }
            spawn_delayed_power("reboot")?;
            Ok("Bilgisayar yeniden başlatılıyor.".into())
        }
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
pub fn is_protected_process(name: &str) -> bool {
    let f = fold(name);
    const PROTECTED: &[&str] = &[
        "init",
        "systemd",
        "kwin",
        "kwinwayland",
        "plasmashell",
        "dbus",
        "dbusdaemon",
        "pipewire",
        "wireplumber",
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
    f.len() < 3 || PROTECTED.iter().any(|p| f == *p || f.contains(p))
}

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
        let script = format!("tell application \"{}\" to quit", t.replace('"', "\\\""));
        let st = Command::new("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| e.to_string())?;
        return if st.success() {
            Ok(format!("\"{t}\" kapatıldı."))
        } else {
            Err(format!("\"{t}\" kapatılamadı"))
        };
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let user = std::env::var("USER").unwrap_or_default();
        let mut cmd = Command::new("pkill");
        if !user.is_empty() {
            cmd.args(["-u", &user]);
        }
        let st = cmd
            .args(["-i", "-f", t])
            .status()
            .map_err(|e| format!("pkill çalıştırılamadı: {e}"))?;
        if st.success() {
            Ok(format!("\"{t}\" kapatıldı."))
        } else {
            Err(format!(
                "\"{t}\" adında çalışan kullanıcı uygulaması bulunamadı"
            ))
        }
    }
    #[cfg(windows)]
    {
        let esc = t.replace('\'', "''");
        let st = Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("Get-Process | Where-Object {{ $_.ProcessName -like '*{esc}*' }} | Stop-Process")])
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

    #[test]
    fn guc_onay_kapisi_ve_korumali_surecler() {
        // Onaysız shutdown ve reboot KESİNLİKLE reddedilmeli!
        let err = power("shutdown", false).unwrap_err();
        assert!(err.contains("ONAY GEREKİYOR"), "{err}");
        let err = power("reboot", false).unwrap_err();
        assert!(err.contains("ONAY GEREKİYOR"), "{err}");
        // Korumalı süreçler kapatılamaz:
        assert!(is_protected_process("systemd"));
        assert!(is_protected_process("kwin_wayland"));
        assert!(is_protected_process("vyra-app"));
        assert!(is_protected_process("claude"));
        assert!(!is_protected_process("spotify"));
        assert!(!is_protected_process("herdr"));
    }
}
