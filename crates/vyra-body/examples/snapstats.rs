//! Geliştirme aracı: erişilebilirlik ağacının yalnız istatistiğini yazar (içerik yazdırmaz).
use vyra_core::body::Body;
fn main() {
    let b = vyra_body::linux::LinuxBody::new().expect("beden");
    let app = std::env::args().nth(1);
    let t = std::time::Instant::now();
    match b.snapshot(app.as_deref(), None, 400) {
        Ok(n) => {
            let mut h = std::collections::BTreeMap::<String, usize>::new();
            for x in &n {
                *h.entry(x.role.clone()).or_default() += 1;
            }
            let with_rect = n.iter().filter(|x| x.rect.is_some()).count();
            println!(
                "{} öğe, {} tanesinin konumu var, {:?}",
                n.len(),
                with_rect,
                t.elapsed()
            );
            println!("{h:?}");
        }
        Err(e) => println!("hata: {e}"),
    }
}
