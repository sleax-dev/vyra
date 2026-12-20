//! Soru-yanıt geçmişi (`<veri>/history.jsonl`): yalnız metin, yalnız bu bilgisayarda. Ses ve görüntü yazılmaz.
use crate::ipc::data_dir;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Dosya bu kadar satırı geçince en eskiler atılır (sınırsız büyümesin).
const KEEP: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Unix zamanı (sn).
    pub t: u64,
    pub q: String,
    pub a: String,
    /// "local" (hızlı yol), "agent", "stopped", "error".
    pub via: String,
}

fn path() -> PathBuf {
    data_dir().join("history.jsonl")
}

pub fn add(q: &str, a: &str, via: &str) {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let e = Entry {
        t,
        q: q.trim().into(),
        a: a.trim().into(),
        via: via.into(),
    };
    if e.q.is_empty() {
        return;
    }
    let _ = add_at(&path(), &e);
}

fn add_at(p: &Path, e: &Entry) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)] // sorular kişisel: yalnız kullanıcı okuyabilsin
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(p)?;
    writeln!(f, "{}", serde_json::to_string(e)?)?;
    drop(f);
    // Kırpma ara sıra: dosya KEEP'in iki katına çıkınca son KEEP satır kalır.
    let all = std::fs::read_to_string(p)?;
    let n = all.lines().count();
    if n > KEEP * 2 {
        let keep: Vec<&str> = all.lines().skip(n - KEEP).collect();
        std::fs::write(p, keep.join("\n") + "\n")?;
    }
    Ok(())
}

/// En yeni önce.
pub fn list() -> Vec<Entry> {
    list_at(&path())
}

fn list_at(p: &Path) -> Vec<Entry> {
    let mut v: Vec<Entry> = std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    v.reverse();
    v.truncate(KEEP);
    v
}

pub fn clear() -> std::io::Result<()> {
    match std::fs::remove_file(path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yazar_okur_kirpar() {
        let p = std::env::temp_dir().join(format!("vyra-hist-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        for i in 0..(KEEP * 2 + 5) {
            let e = Entry {
                t: i as u64,
                q: format!("s{i}"),
                a: "y".into(),
                via: "agent".into(),
            };
            add_at(&p, &e).unwrap();
        }
        std::fs::write(&p, std::fs::read_to_string(&p).unwrap() + "bozuk satır\n").unwrap();
        let v = list_at(&p);
        assert_eq!(v.len(), KEEP);
        assert_eq!(
            v[0].q,
            format!("s{}", KEEP * 2 + 4),
            "en yeni önce, bozuk satır atlanır"
        );
        let _ = std::fs::remove_file(&p);
    }
}
