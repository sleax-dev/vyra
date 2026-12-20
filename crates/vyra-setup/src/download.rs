//! Güvenli indirme: yalnız https (test için 127.0.0.1 http), sabit SHA-256, devam ettirilebilir, atomik yazım.
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub struct Item<'a> {
    pub url: &'a str,
    /// Küçük harf onaltılık SHA-256. Boş olamaz: doğrulanmamış indirme yok.
    pub sha256: &'a str,
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://127.0.0.1")
}

fn hash_file(p: &Path) -> Result<String> {
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// `progress(indirilen, toplam)` çağrılır. Hedef zaten doğruysa ağa gitmez.
pub fn download(
    item: &Item,
    dest: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<()> {
    if item.sha256.len() != 64 {
        bail!("geçerli bir SHA-256 gerekli");
    }
    if !allowed(item.url) {
        bail!("yalnız https adresleri indirilir: {}", item.url);
    }
    if dest.exists() && hash_file(dest)? == item.sha256 {
        return Ok(());
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = part_path(dest);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();

    for attempt in 0..2 {
        let have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let mut req = agent.get(item.url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let resp = req
            .call()
            .with_context(|| format!("bağlanılamadı: {}", item.url))?;
        let status = resp.status().as_u16();
        let (mut file, mut done) = match status {
            206 => (OpenOptions::new().append(true).open(&part)?, have),
            200 => (File::create(&part)?, 0), // sunucu Range'i yok saydı, baştan
            416 if attempt == 0 => {
                // kısmi dosya sunucuya göre geçersiz: sil, baştan dene
                let _ = fs::remove_file(&part);
                continue;
            }
            s => bail!("sunucu {s} döndü: {}", item.url),
        };
        let len: Option<u64> = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
        let total = len.map(|l| l + done);
        let mut body = resp.into_body().into_reader();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = body.read(&mut buf).context("indirme kesildi")?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        file.flush()?;
        drop(file);
        if hash_file(&part)? != item.sha256 {
            let _ = fs::remove_file(&part);
            bail!("SHA-256 uyuşmuyor, dosya silindi: {}", item.url);
        }
        fs::rename(&part, dest)?;
        return Ok(());
    }
    bail!("indirme tamamlanamadı: {}", item.url)
}

/// Üretici betiği gibi **sabitlenemeyen** küçük bir dosyayı belleğe indirir ve SHA-256'sını hesaplar.
/// Yalnız https, en çok `max` bayt. Çağıran özeti kullanıcıya gösterip onay almadan çalıştırmamalıdır.
pub fn fetch_unpinned(url: &str, max: u64) -> Result<(Vec<u8>, String)> {
    if !url.starts_with("https://") {
        bail!("yalnız https adresleri indirilir: {url}");
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let resp = agent
        .get(url)
        .call()
        .with_context(|| format!("bağlanılamadı: {url}"))?;
    if resp.status().as_u16() != 200 {
        bail!("sunucu {} döndü: {url}", resp.status().as_u16());
    }
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take(max + 1)
        .read_to_end(&mut buf)
        .context("indirme kesildi")?;
    if buf.len() as u64 > max {
        bail!("dosya beklenenden büyük (> {max} bayt): {url}");
    }
    let sha = hex::encode(Sha256::digest(&buf));
    Ok((buf, sha))
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    /// Range destekleyen tek amaçlı sunucu; `kes` ise ilk yanıtta gövdeyi yarıda keser.
    fn serve(data: Vec<u8>, ignore_range: bool) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/f", l.local_addr().unwrap().port());
        thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut start = 0usize;
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 2 {
                    if let Some(v) = line.to_lowercase().strip_prefix("range: bytes=") {
                        start = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut s = s;
                if ignore_range || start == 0 {
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    );
                    let _ = s.write_all(&data);
                } else if start >= data.len() {
                    let _ = write!(s, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else {
                    let body = &data[start..];
                    let _ = write!(s, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(body);
                }
            }
        });
        url
    }

    fn sha(d: &[u8]) -> String {
        hex::encode(Sha256::digest(d))
    }

    #[test]
    fn indirir_dogrular_ve_tekrar_ag_kullanmaz() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let url = serve(data.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.bin");
        let h = sha(&data);
        download(
            &Item {
                url: &url,
                sha256: &h,
            },
            &dest,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        // sunucu yokmuş gibi: hedef zaten doğru olduğundan ağa gitmemeli
        download(
            &Item {
                url: "http://127.0.0.1:1/yok",
                sha256: &h,
            },
            &dest,
            &mut |_, _| {},
        )
        .unwrap();
    }

    #[test]
    fn kismi_dosyadan_devam_eder() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 253) as u8).collect();
        let url = serve(data.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.bin");
        fs::write(part_path(&dest), &data[..40_000]).unwrap();
        let mut ilk = None;
        download(
            &Item {
                url: &url,
                sha256: &sha(&data),
            },
            &dest,
            &mut |d, _| {
                ilk.get_or_insert(d);
            },
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(
            ilk.unwrap() > 40_000,
            "baştan değil, kaldığı yerden devam etmeli"
        );
    }

    #[test]
    fn range_yok_sayilirsa_bastan_indirir() {
        let data: Vec<u8> = vec![7; 50_000];
        let url = serve(data.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.bin");
        fs::write(part_path(&dest), &data[..10_000]).unwrap();
        download(
            &Item {
                url: &url,
                sha256: &sha(&data),
            },
            &dest,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn yanlis_hash_dosyayi_silip_hata_verir() {
        let url = serve(vec![1, 2, 3], false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.bin");
        let kotu = "0".repeat(64);
        assert!(download(
            &Item {
                url: &url,
                sha256: &kotu
            },
            &dest,
            &mut |_, _| {}
        )
        .is_err());
        assert!(!dest.exists() && !part_path(&dest).exists());
    }

    #[test]
    fn http_ve_bos_hash_reddedilir() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("x");
        assert!(download(
            &Item {
                url: "http://example.com/a",
                sha256: &"0".repeat(64)
            },
            &d,
            &mut |_, _| {}
        )
        .is_err());
        assert!(download(
            &Item {
                url: "https://example.com/a",
                sha256: ""
            },
            &d,
            &mut |_, _| {}
        )
        .is_err());
    }
}
