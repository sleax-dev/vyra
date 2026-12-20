//! Giriş aygıtı adlarını yazar (`VYRA_MIC` / ayarlardaki mikrofon adı bunlardan biri olmalı).
fn main() {
    for d in vyra_audio::input_devices() {
        println!("{d}");
    }
}
