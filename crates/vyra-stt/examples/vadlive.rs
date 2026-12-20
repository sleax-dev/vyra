//! Geliştirme aracı: `vadlive <silero.bin> [sn]` gerçek mikrofonu dinler; her cümle için enerji VAD ve Silero kararını
//! yazar (yalnız süre ve karar; ses saklanmaz, metne çevrilmez, hiçbir yere gitmez).
use vyra_audio::vad::{Vad, VadEvent};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let g = vyra_stt::SpeechGate::load(std::path::Path::new(&a[1])).unwrap();
    let secs: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(30);
    let (_l, rx) = vyra_audio::listen(None).expect("mikrofon");
    let mut v = Vad::new();
    let (mut start, mut passed, mut rejected, mut dropped) = (0, 0, 0, 0);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while std::time::Instant::now() < end {
        let Ok(c) = rx.recv_timeout(std::time::Duration::from_millis(200)) else {
            continue;
        };
        for e in v.push(&c) {
            match e {
                VadEvent::SpeechStart => start += 1,
                VadEvent::Dropped => dropped += 1,
                VadEvent::Utterance(u) => {
                    let sec = u.len() as f32 / 16000.0;
                    match g.speech(&u).unwrap() {
                        Some(s) => {
                            passed += 1;
                            println!(
                                "cümle {sec:.1} sn → Silero GEÇTİ ({:.1} sn insan sesi)",
                                s.len() as f32 / 16000.0
                            )
                        }
                        None => {
                            rejected += 1;
                            println!("cümle {sec:.1} sn → Silero reddetti")
                        }
                    }
                }
                VadEvent::Level(_) | VadEvent::Pause(_) | VadEvent::Resume => {}
            }
        }
    }
    println!("{secs} sn: başlangıç {start}, atılan {dropped}, Silero reddetti {rejected}, Whisper'a gidecek {passed}");
}
