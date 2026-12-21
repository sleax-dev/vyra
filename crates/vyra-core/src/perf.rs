//! Hafif yerel gecikme telemetrisi (`<veri>/perf.jsonl`, `0600`, en fazla 200 kayıt).
//! Yalnız işlem türü ve milisaniye kaydeder — konuşma metni, pencere içeriği veya sır asla yazılmaz.
use crate::ipc::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const KEEP: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub t: u64,
    pub kind: String,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct KindStats {
    pub count: usize,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub last_ms: u64,
}

fn path() -> PathBuf {
    data_dir().join("perf.jsonl")
}

/// Tek bir zamanlama örneğini hızlıca kaydeder (hata sessizce yutulur, ana akışı asla bozmaz).
pub fn record(kind: &str, ms: u64, tag: Option<&str>) {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = Sample {
        t,
        kind: kind.to_string(),
        ms,
        tag: tag.map(str::to_string),
    };
    let _ = append_at(&path(), &s);
}

fn append_at(p: &Path, s: &Sample) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let mut o = fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(p)?;
    writeln!(f, "{}", serde_json::to_string(s)?)?;
    drop(f);
    if let Ok(all) = fs::read_to_string(p) {
        let n = all.lines().count();
        if n > KEEP * 2 {
            let keep: Vec<&str> = all.lines().skip(n - KEEP).collect();
            let _ = fs::write(p, keep.join("\n") + "\n");
        }
    }
    Ok(())
}

/// Tür bazlı p50 / p95 / son ölçüm özeti.
pub fn summary() -> BTreeMap<String, KindStats> {
    summary_at(&path())
}

fn summary_at(p: &Path) -> BTreeMap<String, KindStats> {
    let mut groups: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut last: BTreeMap<String, u64> = BTreeMap::new();
    let Ok(raw) = fs::read_to_string(p) else {
        return BTreeMap::new();
    };
    for line in raw.lines() {
        let Ok(s) = serde_json::from_str::<Sample>(line) else {
            continue;
        };
        groups.entry(s.kind.clone()).or_default().push(s.ms);
        last.insert(s.kind, s.ms);
    }
    let mut out = BTreeMap::new();
    for (k, mut vs) in groups {
        let count = vs.len();
        vs.sort_unstable();
        let p50_ms = vs[count / 2];
        let p95_ms = vs[((count * 95) / 100).min(count - 1)];
        let last_ms = last.get(&k).copied().unwrap_or(p50_ms);
        out.insert(
            k,
            KindStats {
                count,
                p50_ms,
                p95_ms,
                last_ms,
            },
        );
    }
    out
}

/// Tek satırlık okunabilir özet (durum çıktıları için).
pub fn format_summary() -> String {
    let stats = summary();
    if stats.is_empty() {
        return String::new();
    }
    stats
        .into_iter()
        .map(|(k, v)| format!("{k}: p50={}ms/p95={}ms (n={})", v.p50_ms, v.p95_ms, v.count))
        .collect::<Vec<_>>()
        .join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yazar_ozetler_ve_kirpar() {
        let p = std::env::temp_dir().join(format!("vyra-perf-{}.jsonl", std::process::id()));
        let _ = fs::remove_file(&p);
        for ms in [10u64, 20, 30, 40, 100] {
            append_at(
                &p,
                &Sample {
                    t: 1,
                    kind: "screenshot".into(),
                    ms,
                    tag: None,
                },
            )
            .unwrap();
        }
        let s = summary_at(&p);
        let st = &s["screenshot"];
        assert_eq!(st.count, 5);
        assert_eq!(st.p50_ms, 30);
        assert_eq!(st.p95_ms, 100);
        assert_eq!(st.last_ms, 100);
        let _ = fs::remove_file(&p);
    }
}
