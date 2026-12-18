//! Elle deneme: `cargo run -p vyra-core --example findapp -- "zen browser" discord` (açmaz, yalnız bulur).
fn main() {
    for q in std::env::args().skip(1) {
        #[cfg(all(unix, not(target_os = "macos")))]
        println!("{q:>20} → {:?}", vyra_core::launch::find_desktop(&q));
    }
}
