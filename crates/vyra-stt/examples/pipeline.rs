//! Geliştirme aracı: `pipeline <whisper.bin> <silero.bin> <ses.wav>...` WAV'ları sırayla (aralarında 0,9 sn sessizlik,
//! başta 8 sn sürekli gürültü, ortada tıkırtılar) mikrofondan geliyormuş gibi enerji VAD → Silero → Whisper hattından geçirir.
use vyra_audio::vad::{Vad, VadEvent};

fn wav(p: &str) -> Vec<f32> {
    let mut r = hound::WavReader::open(p).unwrap();
    let spec = r.spec();
    let pcm: Vec<f32> = r
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();
    vyra_stt::to_16k_mono(&pcm, spec.sample_rate, spec.channels)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = vyra_stt::Transcriber::load(std::path::Path::new(&a[1])).unwrap();
    let g = vyra_stt::SpeechGate::load(std::path::Path::new(&a[2])).unwrap();
    let mut s: Vec<f32> = vec![0.0005; 16_000 / 2];
    let mut seed = 12345u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 8_388_608.0 - 1.0
    };
    s.extend((0..16_000 * 8).map(|_| rnd() * 0.05)); // klima/video gibi sürekli ses
    s.extend(vec![0.0005; 16_000]);
    for k in 0..6 {
        // klavye tıkırtıları
        s.extend((0..1600).map(|i| rnd() * 0.4 * (-(i as f32) / 300.0).exp()));
        s.extend(vec![0.0005; 5_000 + k * 700]);
    }
    for f in &a[3..] {
        s.extend(wav(f));
        s.extend(vec![0.0005; 14_400]); // 0,9 sn sessizlik
    }
    s.extend(vec![0.0005; 16_000]);
    let mut v = Vad::new();
    let t0 = std::time::Instant::now();
    for c in s.chunks(777) {
        for e in v.push(c) {
            match e {
                VadEvent::SpeechStart => println!("[vad] konuşma başladı"),
                VadEvent::Dropped => println!("[vad] atıldı"),
                VadEvent::Utterance(u) => {
                    let sec = u.len() as f32 / 16_000.0;
                    match g.speech(&u).unwrap() {
                        None => println!("[vad] cümle {sec:.1} sn → Silero: konuşma yok, atıldı"),
                        Some(sp) => {
                            let t1 = std::time::Instant::now();
                            let txt = t.transcribe(&sp, Some("tr")).unwrap();
                            println!(
                                "[vad] cümle {sec:.1} sn → Silero {:.1} sn → Whisper {:?}: {txt:?} (halüsinasyon: {})",
                                sp.len() as f32 / 16_000.0,
                                t1.elapsed(),
                                vyra_stt::is_hallucination(&txt, Some("tr"))
                            );
                        }
                    }
                }
                VadEvent::Level(_) | VadEvent::Pause(_) | VadEvent::Resume => {}
            }
        }
    }
    println!(
        "toplam ses {:.0} sn, işlem {:?}",
        s.len() as f32 / 16_000.0,
        t0.elapsed()
    );
}
