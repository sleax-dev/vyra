//! Ekran görüntüsü süresi: `cargo run --release -p vyra-body --example shotbench`
fn main() {
    for _ in 0..4 {
        let t = std::time::Instant::now();
        let s = vyra_body::shot::capture((0, 0, 3840, 1080));
        println!(
            "{:?} {:?}",
            t.elapsed(),
            s.map(|s| (s.width, s.height, s.jpeg.len()))
        );
    }
}
