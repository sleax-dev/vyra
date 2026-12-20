//! Gecikme sıçraması ölçümü: aynı klibi N kez Silero + Whisper'dan geçirir, ayrı süreleri yazar.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = vyra_stt::Transcriber::load(std::path::Path::new(&a[1])).unwrap();
    let g = vyra_stt::SpeechGate::load(std::path::Path::new(&a[2])).unwrap();
    let clips: Vec<Vec<f32>> = a[3..]
        .iter()
        .map(|f| {
            let mut r = hound::WavReader::open(f).unwrap();
            let spec = r.spec();
            let pcm: Vec<f32> = r
                .samples::<i16>()
                .map(|s| s.unwrap() as f32 / 32768.0)
                .collect();
            vyra_stt::to_16k_mono(&pcm, spec.sample_rate, spec.channels)
        })
        .collect();
    for i in 0..clips.len() * 2 {
        let pcm = &clips[i % clips.len()];
        let t0 = std::time::Instant::now();
        let sp = g.speech(pcm).unwrap().unwrap_or(pcm.clone());
        let t1 = t0.elapsed();
        let langs = [Some("en"), None, Some("de"), Some("tr"), None];
        let l = langs[i % langs.len()];
        let out = t.transcribe(&sp, l).unwrap();
        println!(
            "{i:>2} {:<4} {:.1}sn silero {:>5}ms whisper {:>5}ms {out}",
            l.unwrap_or("oto"),
            pcm.len() as f32 / 16000.0,
            t1.as_millis(),
            (t0.elapsed() - t1).as_millis()
        );
    }
}
