//! Geliştirme aracı: metni yazar. `cargo run -p vyra-body --example typeprobe -- "Çalış"`
use vyra_core::body::Body;
fn main() {
    let t = std::env::args().nth(1).expect("metin ver");
    vyra_body::linux::LinuxBody::new()
        .expect("beden")
        .type_text(&t)
        .unwrap();
}
