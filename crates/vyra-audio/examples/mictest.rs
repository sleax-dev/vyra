//! Geliştirme aracı: mikrofonu N sn kaydeder, süre ve seviyeyi yazar (ses diske yazılmaz).
fn main() {
    let secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    let rec = vyra_audio::start().expect("mikrofon açılamadı");
    std::thread::sleep(std::time::Duration::from_secs(secs));
    let c = rec.stop().unwrap();
    let frames = c.samples.len() / c.channels as usize;
    let rms = (c.samples.iter().map(|s| s * s).sum::<f32>() / c.samples.len().max(1) as f32).sqrt();
    let peak = c.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    println!(
        "{} Hz, {} kanal, {} kare ({:.2} sn), RMS {:.4}, tepe {:.3}",
        c.rate,
        c.channels,
        frames,
        frames as f32 / c.rate as f32,
        rms,
        peak
    );
}
