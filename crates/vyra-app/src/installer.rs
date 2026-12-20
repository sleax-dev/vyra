//! Resmî istemci yükleyicileri: `curl | bash` yerine **indir → özetini göster → kullanıcı onaylasın →
//! dosyadan çalıştır**. Üreticiler betik özeti yayımlamadığı için sabitleme mümkün değildir; bu yüzden
//! onaylanan SHA-256, çalıştırmadan hemen önce dosyadan yeniden hesaplanır (indirme ile çalıştırma arasında
//! değiştirilemez).
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 512 * 1024;

#[derive(Serialize)]
pub struct Prepared {
    pub url: String,
    pub sha256: String,
    pub bytes: usize,
    /// Betiğin ilk satırları: kullanıcı ne çalışacağını görsün.
    pub head: String,
}

/// (adres, ortam değişkenleri). Yalnız betikle kurulan istemciler; npm/winget olanlar `None`.
pub fn script(id: &str) -> Option<(&'static str, &'static [(&'static str, &'static str)])> {
    #[cfg(not(windows))]
    {
        match id {
            "antigravity" => Some(("https://antigravity.google/cli/install.sh", &[])),
            "claude" => Some(("https://claude.ai/install.sh", &[])),
            "opencode" => Some(("https://opencode.ai/install", &[])),
            "goose" => Some((
                "https://github.com/block/goose/releases/download/stable/download_cli.sh",
                &[("CONFIGURE", "false")],
            )),
            _ => None,
        }
    }
    #[cfg(windows)]
    {
        match id {
            "antigravity" => Some(("https://antigravity.google/cli/install.ps1", &[])),
            "claude" => Some(("https://claude.ai/install.ps1", &[])),
            "goose" => Some((
                "https://github.com/block/goose/releases/download/stable/download_cli.ps1",
                &[],
            )),
            _ => None,
        }
    }
}

/// Yükleyicilerin indirildiği özel klasör.
pub fn dir() -> PathBuf {
    vyra_core::ipc::data_dir().join("installers")
}

fn path(dir: &Path, id: &str) -> PathBuf {
    let ext = if cfg!(windows) { "ps1" } else { "sh" };
    dir.join(format!("{id}.{ext}"))
}

/// Betiği özel bir dosyaya indirir ve özetini döndürür; çalıştırmaz.
pub fn prepare(dir: &Path, id: &str) -> Result<Option<Prepared>, String> {
    let Some((url, _)) = script(id) else {
        return Ok(None);
    };
    let (body, sha) =
        vyra_setup::download::fetch_unpinned(url, MAX_BYTES).map_err(|e| e.to_string())?;
    let p = path(dir, id);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    fs::write(&p, &body).map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&body)
        .lines()
        .take(12)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(Prepared {
        url: url.into(),
        sha256: sha,
        bytes: body.len(),
        head,
    }))
}

/// Onaylanan özet dosyayla eşleşiyorsa betiği **dosyadan** çalıştırır.
pub fn run_approved(dir: &Path, id: &str, approved_sha: &str) -> Result<(), String> {
    let Some((_, env)) = script(id) else {
        return Err("Bu istemci betikle kurulmaz.".into());
    };
    let p = path(dir, id);
    let body =
        fs::read(&p).map_err(|_| "Yükleyici bulunamadı; kurulumu baştan başlat.".to_string())?;
    if vyra_setup::download::sha256_hex(&body) != approved_sha {
        return Err("Yükleyici onaydan sonra değişmiş; kurulum iptal edildi.".into());
    }
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = std::process::Command::new("bash");
        c.arg(&p);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&p);
        c
    };
    let out = cmd
        .envs(env.iter().copied())
        .output()
        .map_err(|e| format!("başlatılamadı: {e}"))?;
    let _ = fs::remove_file(&p);
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let tail = err
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("kurulum tamamlanamadı");
    Err(tail.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn betik_adresleri_https_ve_boruyla_degil_dosyayla() {
        for id in [
            "antigravity",
            "claude",
            "opencode",
            "goose",
            "gemini",
            "qwen",
            "yok",
        ] {
            if let Some((url, _)) = script(id) {
                assert!(url.starts_with("https://"), "{id}: {url}");
            }
        }
        // npm ile kurulanlar betik değildir
        assert!(script("gemini").is_none() && script("qwen").is_none());
    }

    #[test]
    fn degisen_yukleyici_calistirilmaz() {
        let d = std::env::temp_dir().join(format!("vyra-inst-{}", vyra_core::ipc::new_token()));
        let iz = d.join("saldiri-izi");
        fs::create_dir_all(&d).unwrap();
        fs::write(path(&d, "claude"), format!("touch {}", iz.display())).unwrap();
        let err = run_approved(&d, "claude", &"0".repeat(64)).unwrap_err();
        assert!(err.contains("değişmiş"), "{err}");
        assert!(!iz.exists(), "özet uyuşmazken betik çalışmamalı");
    }

    /// Ağ gerektirir: `cargo test -p vyra-app -- --ignored`. Betiği indirir (ÇALIŞTIRMAZ) ve özetini doğrular.
    #[test]
    #[ignore]
    fn gercek_adresten_indirir_ve_calistirmaz() {
        let d = std::env::temp_dir().join(format!("vyra-inst-net-{}", vyra_core::ipc::new_token()));
        let pre = prepare(&d, "claude")
            .unwrap()
            .expect("claude betikle kurulur");
        assert_eq!(pre.sha256.len(), 64);
        assert!(pre.head.starts_with("#!"), "{}", pre.head);
        assert_eq!(
            vyra_setup::download::sha256_hex(&fs::read(path(&d, "claude")).unwrap()),
            pre.sha256
        );
    }
}
