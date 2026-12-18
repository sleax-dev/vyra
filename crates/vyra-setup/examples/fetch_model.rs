//! Geliştirme aracı: `fetch_model <id> [hedef-dizin]` katalogdaki modeli indirir ve doğrular.
use vyra_setup::{download::download, models};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let m = models::find(&a[1]).expect("bilinmeyen model");
    let dir = a
        .get(2)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| vyra_core::ipc::data_dir().join("models"));
    let dest = dir.join(m.file);
    let url = m.url();
    println!(
        "{} ({} MB, {}) → {}",
        m.id,
        m.size / 1_000_000,
        m.license,
        dest.display()
    );
    let mut last = 0;
    download(&m.item(&url), &dest, &mut |d, t| {
        let p = t.map(|t| d * 100 / t).unwrap_or(0);
        if p >= last + 20 {
            last = p;
            println!("  %{p}");
        }
    })
    .expect("indirme");
    println!("tamam, SHA-256 doğrulandı");
}
