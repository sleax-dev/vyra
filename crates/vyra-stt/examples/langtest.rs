//! Çok dilli zor koşul testi: `langtest <whisper.bin> <silero.bin> <liste.tsv>` (satır: dil \t wav \t beklenen metin).
//! Her klip: temiz, gürültülü (10 dB), kısık (x0.08), kırpılmış (x4); dil seçili ve otomatik. Karakter hata oranı yazar.
fn wav(p: &str) -> Vec<f32> {
    let mut r = hound::WavReader::open(p).unwrap();
    let spec = r.spec();
    let pcm: Vec<f32> = r
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();
    vyra_stt::to_16k_mono(&pcm, spec.sample_rate, spec.channels)
}

fn norm(s: &str) -> Vec<char> {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn cer(want: &str, got: &str) -> f32 {
    let (a, b) = (norm(want), norm(got));
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + (ca != cb) as usize)
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()] as f32 / a.len().max(1) as f32
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = vyra_stt::Transcriber::load(std::path::Path::new(&a[1])).unwrap();
    let g = vyra_stt::SpeechGate::load(std::path::Path::new(&a[2])).unwrap();
    let mut seed = 7u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 8_388_608.0 - 1.0
    };
    let (mut n, mut sum, mut fails) = (0, 0.0f32, vec![]);
    for line in std::fs::read_to_string(&a[3]).unwrap().lines() {
        let mut it = line.splitn(3, '\t');
        let (lang, path, want) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
        let clean = wav(path);
        let rms = (clean.iter().map(|s| s * s).sum::<f32>() / clean.len() as f32).sqrt();
        // kahverengi gürültü (vantilatör/klima gibi), konuşmadan 10 dB aşağıda
        let mut b = 0.0f32;
        let noise: Vec<f32> = (0..clean.len())
            .map(|_| {
                b = (b + rnd() * 0.02) * 0.995;
                b
            })
            .collect();
        let nrms = (noise.iter().map(|s| s * s).sum::<f32>() / noise.len() as f32)
            .sqrt()
            .max(1e-9);
        let k = rms / nrms / 10f32.powf(10.0 / 20.0);
        let conds: Vec<(&str, Vec<f32>)> = vec![
            ("temiz", clean.clone()),
            (
                "gürültü10dB",
                clean.iter().zip(&noise).map(|(s, z)| s + z * k).collect(),
            ),
            ("kısık", clean.iter().map(|s| s * 0.08).collect()),
            (
                "kırpık",
                clean.iter().map(|s| (s * 4.0).clamp(-1.0, 1.0)).collect(),
            ),
        ];
        for (name, pcm) in conds {
            for l in [Some(lang), None] {
                let t0 = std::time::Instant::now();
                let gated = g.speech(&pcm).unwrap();
                let Some(sp) = gated else {
                    println!(
                        "{lang} {name:<12} {:<4} SILERO REDDETTİ  | {want}",
                        l.unwrap_or("oto")
                    );
                    fails.push(format!("{lang}/{name}/{}: silero", l.unwrap_or("oto")));
                    continue;
                };
                let got = t.transcribe(&sp, l).unwrap_or_default();
                let ms = t0.elapsed().as_millis();
                let fake = vyra_stt::is_hallucination(&got, l);
                let e = cer(want, &got);
                n += 1;
                sum += e;
                if e > 0.35 || fake {
                    fails.push(format!(
                        "{lang}/{name}/{}: cer {:.2}{} {got:?}",
                        l.unwrap_or("oto"),
                        e,
                        if fake { " UYDURMA SANILDI" } else { "" }
                    ));
                }
                let local = vyra_core::clock::answer(&got)
                    .or_else(|| vyra_core::launch::open_intent(&got).map(|x| format!("aç:{x}")));
                println!(
                    "{lang} {name:<12} {:<4} {ms:>4}ms cer {e:.2}{} | {got} | hızlı: {local:?}",
                    l.unwrap_or("oto"),
                    if fake { " [uydurma]" } else { "" }
                );
            }
        }
    }
    println!(
        "\nortalama karakter hata oranı {:.3} ({n} çeviri)",
        sum / n.max(1) as f32
    );
    println!("sorunlu {}:\n{}", fails.len(), fails.join("\n"));
}
