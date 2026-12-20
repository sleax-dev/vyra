//! Geliştirme aracı: `transcribe <model.bin> <ses.wav> [dil] [silero.bin]` (WAV 16-bit PCM). Ekrana pencere açmaz.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = vyra_stt::Transcriber::load(std::path::Path::new(&a[1])).unwrap();
    let mut r = hound::WavReader::open(&a[2]).unwrap();
    let spec = r.spec();
    let pcm: Vec<f32> = r
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();
    let pcm = vyra_stt::to_16k_mono(&pcm, spec.sample_rate, spec.channels);
    let mut pcm = pcm;
    if let Some(g) = a.get(4) {
        let g = vyra_stt::SpeechGate::load(std::path::Path::new(g)).unwrap();
        let t0 = std::time::Instant::now();
        let r = g.speech(&pcm).unwrap();
        println!(
            "kapı: {:?} sürede {} → {}",
            t0.elapsed(),
            pcm.len(),
            r.as_ref().map_or(0, |v| v.len())
        );
        match r {
            Some(v) => pcm = v,
            None => return println!("(konuşma yok, Whisper çalıştırılmadı)"),
        }
    }
    let start = std::time::Instant::now();
    let wake = a.get(5).map(|s| s.as_str()).unwrap_or("Hey Vyra");
    let out = t
        .transcribe_with_wake(
            &pcm,
            a.get(3).map(|s| s.as_str()).filter(|s| *s != "auto"),
            wake,
        )
        .unwrap();
    println!(
        "{:?} sn ses → {:?} sürede: {out}",
        pcm.len() as f32 / 16000.0,
        start.elapsed()
    );
}
