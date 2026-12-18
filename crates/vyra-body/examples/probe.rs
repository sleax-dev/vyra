//! Geliştirme aracı: imleci x y noktasına taşır (tıklamaz). `cargo run -p vyra-body --example probe -- 2000 500`
use vyra_core::body::{Body, Button, Target};
fn main() {
    let a: Vec<i32> = std::env::args()
        .skip(1)
        .filter_map(|v| v.parse().ok())
        .collect();
    let b = vyra_body::linux::LinuxBody::new().expect("beden");
    let (x, y) = (a[0], a[1]);
    if a.get(2) == Some(&1) {
        b.click(Target::Xy(x, y), Button::Left).unwrap();
    } else {
        // yalnız taşı: tıklamadan
        b.click_move_only(x, y).unwrap();
    }
}
