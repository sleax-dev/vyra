//! Enerji tabanlı konuşma algılama (VAD): sürekli açık mikrofonda cümle sınırlarını bulur.
//! 16 kHz tek kanal girdi; 20 ms'lik karelerle çalışır. Bu katman ucuz bir ön kapıdır: asıl "konuşma mı,
//! gürültü mü" kararı cümle bitince Silero ile (vyra-stt) verilir.
//!
//! Gürültü tabanı kendini hem aşağı hem yukarı uyarlar (eski sürümde yalnız sessizken uyarlanıyordu:
//! ortam eşiğin üstündeyse taban hiç yükselmez, mikrofon sonsuza dek "konuşuyor" sayılırdı).

pub const RATE: usize = 16_000;
const FRAME: usize = RATE / 50; // 20 ms
const MIN_SPEECH_FRAMES: usize = 10; // 200 ms altı konuşma sayılmaz (tıkırtı, öksürük; kısa uyanma sözü "Cano" geçer)
const END_SILENCE_FRAMES: usize = 30; // 600 ms sessizlik cümleyi bitirir (devamı için birleştirme penceresi ayrı)
const EARLY_FRAMES: usize = 15; // 300 ms soluklanmada erken çeviri başlar (Freefall early.py yöntemi)
const KEEP_SILENCE_FRAMES: usize = 10; // Whisper'a giden sesin sonunda bu kadar (200 ms) sessizlik kalır
const PREROLL_FRAMES: usize = 20; // başlangıç ünsüzlerini kesmemek için 400 ms geriye
const MAX_FRAMES: usize = 50 * 25; // tek cümle en çok 25 sn
const CALIBRATION_FRAMES: usize = 15; // açılışta 300 ms ortam ölçülür, bu sürede konuşma aranmaz
const MIN_THRESHOLD: f32 = 0.006;
const PEAK_FLOOR: f32 = 0.15;
const STATIONARY_FRAMES: usize = 50 * 4; // 4 sn boyunca hiç soluklanmayan "konuşma" gürültüdür

/// 100 Hz altını keser (uğultu, fan, masa titreşimi, DC kayması); konuşma enerjisi bunun üstündedir.
struct HighPass {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl HighPass {
    fn new(fc: f32) -> Self {
        let w = 2.0 * std::f32::consts::PI * fc / RATE as f32;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2));
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

#[derive(Debug, PartialEq)]
pub enum VadEvent {
    /// Anlık ses seviyesi (0..1 civarı), arayüz dalga formu için.
    Level(f32),
    /// Konuşma başladı.
    SpeechStart,
    /// Cümle bitti: 16 kHz tek kanal örnekler.
    Utterance(Vec<f32>),
    /// Çok kısa ya da gürültü gibi duran ses atıldı.
    Dropped,
    /// 300 ms soluklanma: cümle burada bitebilir. Örnekler, cümle şimdi biterse gelecek `Utterance` ile
    /// birebir aynıdır; dinleyen erken yazıya çevirip bekleyebilir. Konuşma sürerse `Resume` gelir.
    Pause(Vec<f32>),
    /// `Pause`tan sonra konuşma sürdü: erken çeviri geçersiz.
    Resume,
}

pub struct Vad {
    rest: Vec<f32>,
    hp: HighPass,
    noise: f32,
    calib: Vec<f32>,
    in_speech: bool,
    speech_frames: usize,
    silence_frames: usize,
    loud_run: usize,
    since_dip: usize,
    ema: f32,
    /// Bu cümledeki en yüksek seviye: konuşanın kendi sesi. Bunun çok altındaki ses (uzaktaki ezan, TV,
    /// yan odadaki konuşma) cümleyi sürdürmez.
    peak: f32,
    preroll: std::collections::VecDeque<Vec<f32>>,
    buf: Vec<f32>,
    paused: bool,
}

impl Default for Vad {
    fn default() -> Self {
        Self::new()
    }
}

impl Vad {
    pub fn new() -> Self {
        Self {
            rest: vec![],
            hp: HighPass::new(85.0),
            noise: 0.004,
            calib: vec![],
            in_speech: false,
            speech_frames: 0,
            silence_frames: 0,
            loud_run: 0,
            since_dip: 0,
            ema: 0.0,
            peak: 0.0,
            preroll: Default::default(),
            buf: vec![],
            paused: false,
        }
    }

    /// Konuşmayı başlatan eşik; sürdüren eşik bunun %70'i (titreşimi önler, kelime sonlarını kesmez).
    fn threshold(&self) -> f32 {
        (self.noise * 3.0).max(MIN_THRESHOLD)
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<VadEvent> {
        self.rest.extend_from_slice(samples);
        let mut ev = vec![];
        while self.rest.len() >= FRAME {
            let frame: Vec<f32> = self.rest.drain(..FRAME).collect();
            self.frame(frame, &mut ev);
        }
        ev
    }

    fn frame(&mut self, f: Vec<f32>, ev: &mut Vec<VadEvent>) {
        // 85 Hz yüksek geçiren süzgeç hem RMS ölçümüne hem Whisper/Silero'ya giden sese uygulanır
        // (masa titreşimi, DC kayması ve 50 Hz şebeke uğultusu temizlenir).
        let filtered: Vec<f32> = f.into_iter().map(|s| self.hp.run(s)).collect();
        let e: f32 = filtered.iter().map(|&s| s * s).sum();
        let rms = (e / filtered.len() as f32).sqrt();
        let f = filtered;
        ev.push(VadEvent::Level((rms * 6.0).min(1.0)));

        if self.calib.len() < CALIBRATION_FRAMES {
            self.calib.push(rms);
            if self.calib.len() == CALIBRATION_FRAMES {
                let mut c = self.calib.clone();
                c.sort_by(|a, b| a.total_cmp(b));
                self.noise = c[c.len() * 3 / 10]; // alt çeyrek: açılışta biri konuşuyorsa bile taban makul kalır
            }
            self.preroll.push_back(f);
            return;
        }

        let thr = self.threshold();
        if !self.in_speech {
            // Aşağı hızlı, yukarı yavaş: ortam sürekli yükselirse (klima, video sesi) eşik de onunla yükselir.
            let k = if rms < self.noise { 0.15 } else { 0.004 };
            self.noise += (rms - self.noise) * k;
            self.preroll.push_back(f);
            if self.preroll.len() > PREROLL_FRAMES {
                self.preroll.pop_front();
            }
            self.loud_run = if rms > thr { self.loud_run + 1 } else { 0 };
            if self.loud_run >= 3 {
                // 60 ms üst üste yüksek: konuşma başladı
                self.in_speech = true;
                self.speech_frames = self.loud_run;
                self.silence_frames = 0;
                self.since_dip = 0;
                self.ema = rms;
                self.peak = rms;
                self.buf = self.preroll.drain(..).flatten().collect();
                ev.push(VadEvent::SpeechStart);
            }
            return;
        }

        self.buf.extend_from_slice(&f);
        self.ema += (rms - self.ema) * 0.05;
        self.peak = self.peak.max(rms);
        // Mikrofona yakın konuşan kişinin sesinden ~16 dB aşağıdaki ses arka plandır: sessizlik sayılır.
        if rms > (thr * 0.7).max(self.peak * PEAK_FLOOR) {
            self.speech_frames += 1;
            self.silence_frames = 0;
            if std::mem::take(&mut self.paused) {
                ev.push(VadEvent::Resume);
            }
        } else {
            self.silence_frames += 1;
            if self.silence_frames == EARLY_FRAMES && self.speech_frames >= MIN_SPEECH_FRAMES {
                // Bitişte kırpılacak kadarını şimdiden kırp: örnekler `Utterance` ile aynı olsun.
                let keep = self.buf.len() - (EARLY_FRAMES - KEEP_SILENCE_FRAMES) * FRAME;
                self.paused = true;
                ev.push(VadEvent::Pause(self.buf[..keep].to_vec()));
            }
        }
        // İnsan sesi soluk alır, kelimeler arasında düşer; hiç düşmeyen ses gürültüdür.
        self.since_dip = if rms < thr * 1.6 {
            0
        } else {
            self.since_dip + 1
        };
        if self.since_dip >= STATIONARY_FRAMES {
            self.noise = self.ema / 2.5; // eşik bu seviyenin biraz üstüne çıkar, aynı gürültü bir daha tetiklemez
            self.reset_speech();
            ev.push(VadEvent::Dropped);
            return;
        }
        let frames = self.buf.len() / FRAME;
        if self.silence_frames >= END_SILENCE_FRAMES || frames >= MAX_FRAMES {
            let long_enough = self.speech_frames >= MIN_SPEECH_FRAMES;
            let cut = self.silence_frames.saturating_sub(KEEP_SILENCE_FRAMES) * FRAME;
            self.buf.truncate(self.buf.len().saturating_sub(cut));
            let utt = std::mem::take(&mut self.buf);
            self.reset_speech();
            ev.push(if long_enough {
                VadEvent::Utterance(utt)
            } else {
                VadEvent::Dropped
            });
        }
    }

    fn reset_speech(&mut self) {
        self.in_speech = false;
        self.loud_run = 0;
        self.speech_frames = 0;
        self.silence_frames = 0;
        self.buf.clear();
        self.paused = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, amp: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize)
            .map(|i| amp * (i as f32 * 0.3).sin())
            .collect()
    }

    fn run(v: &mut Vad, s: &[f32]) -> Vec<VadEvent> {
        s.chunks(777).flat_map(|c| v.push(c)).collect()
    }

    fn utterances(ev: &[VadEvent]) -> Vec<usize> {
        ev.iter()
            .filter_map(|e| match e {
                VadEvent::Utterance(u) => Some(u.len()),
                _ => None,
            })
            .collect()
    }

    fn starts(ev: &[VadEvent]) -> usize {
        ev.iter().filter(|e| **e == VadEvent::SpeechStart).count()
    }

    #[test]
    fn erken_ceviri_sesi_bitisle_ayni_devam_edince_gecersiz() {
        let mut v = Vad::new();
        let mut s = tone(0.5, 0.0005);
        s.extend(tone(1.0, 0.2));
        s.extend(tone(0.4, 0.0005)); // soluk: Pause
        s.extend(tone(0.8, 0.2)); // devam: Resume
        s.extend(tone(1.0, 0.0005)); // bitiş: Pause, sonra Utterance
        let ev = run(&mut v, &s);
        let pauses: Vec<&Vec<f32>> = ev
            .iter()
            .filter_map(|e| {
                if let VadEvent::Pause(p) = e {
                    Some(p)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(pauses.len(), 2);
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::Resume).count(), 1);
        let last = ev
            .iter()
            .rev()
            .find_map(|e| {
                if let VadEvent::Utterance(u) = e {
                    Some(u)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(
            pauses[1], last,
            "erken alınan ses bitişteki sesle birebir aynı"
        );
        let i_pause = ev
            .iter()
            .rposition(|e| matches!(e, VadEvent::Pause(_)))
            .unwrap();
        let i_utt = ev
            .iter()
            .rposition(|e| matches!(e, VadEvent::Utterance(_)))
            .unwrap();
        assert!(i_pause < i_utt && !ev[i_pause..i_utt].contains(&VadEvent::Resume));
    }

    #[test]
    fn cumle_bulunur_sessizlik_bitirir() {
        let mut v = Vad::new();
        let mut s = tone(0.5, 0.0005);
        s.extend(tone(1.0, 0.2));
        s.extend(tone(1.0, 0.0005));
        let ev = run(&mut v, &s);
        let utt = utterances(&ev);
        assert_eq!(utt.len(), 1);
        // ~1 sn konuşma + 0,2 sn kalan sessizlik + ön pay; 0,6 sn'lik bitiş sessizliği kırpılmış olmalı
        assert!(
            utt[0] > RATE && utt[0] < 3 * RATE / 2 + RATE / 4,
            "{}",
            utt[0]
        );
        assert!(ev.contains(&VadEvent::SpeechStart));
    }

    #[test]
    fn arka_plan_sesi_cumleyi_uzatmaz() {
        // Kişi yakından konuşur, sonra dışarıdan sürekli daha kısık bir ses (ezan, TV) gelir: cümle biter.
        let mut v = Vad::new();
        let mut s = tone(0.5, 0.0005);
        s.extend(tone(1.0, 0.3));
        s.extend(tone(3.0, 0.03));
        let utt = utterances(&run(&mut v, &s));
        assert!(!utt.is_empty() && utt[0] < 2 * RATE, "{utt:?}");
    }

    #[test]
    fn kisa_tikirti_atilir() {
        let mut v = Vad::new();
        let mut s = tone(0.5, 0.0005);
        s.extend(tone(0.1, 0.3));
        s.extend(tone(1.2, 0.0005));
        let ev = run(&mut v, &s);
        assert!(ev.contains(&VadEvent::Dropped));
        assert!(utterances(&ev).is_empty());
    }

    #[test]
    fn sessiz_ortamda_hicbir_sey_yok() {
        let mut v = Vad::new();
        let ev = run(&mut v, &tone(3.0, 0.001));
        assert!(ev.iter().all(|e| matches!(e, VadEvent::Level(_))));
    }

    #[test]
    fn bastan_gurultulu_ortam_konusma_sayilmaz() {
        // Gerçek hata: ortam RMS ~0,014 iken eski sürümde eşik 0,010 sabitti ve taban yükselmezdi.
        let mut v = Vad::new();
        let ev = run(&mut v, &tone(15.0, 0.02));
        assert_eq!(starts(&ev), 0);
        assert!(utterances(&ev).is_empty());
    }

    #[test]
    fn sonradan_baslayan_surekli_ses_bir_kez_tetikler_sonra_susar() {
        let mut v = Vad::new();
        let mut s = tone(1.0, 0.0005);
        s.extend(tone(20.0, 0.05)); // video açıldı
        let ev = run(&mut v, &s);
        assert!(utterances(&ev).is_empty(), "gürültü cümle olmamalı");
        assert_eq!(starts(&ev), 1, "eşik yükselince yeniden tetiklenmemeli");
    }

    #[test]
    fn dusuk_frekans_ugultu_yok_sayilir() {
        let mut v = Vad::new();
        let hum: Vec<f32> = (0..RATE * 6)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 30.0 * i as f32 / RATE as f32).sin())
            .collect();
        let mut s = tone(0.5, 0.0005);
        s.extend(hum);
        assert_eq!(starts(&run(&mut v, &s)), 0);
    }

    #[test]
    fn kelimeler_arasi_kisa_sessizlik_cumleyi_bolmez() {
        let mut v = Vad::new();
        let mut s = tone(0.5, 0.0005);
        for _ in 0..3 {
            s.extend(tone(0.5, 0.2));
            s.extend(tone(0.3, 0.0005)); // 300 ms nefes < 600 ms
        }
        s.extend(tone(1.0, 0.0005));
        assert_eq!(utterances(&run(&mut v, &s)).len(), 1);
    }
}
