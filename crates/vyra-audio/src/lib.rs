//! Mikrofon kaydı (cpal). Ses yalnız bellekte tutulur, diske yazılmaz.
pub mod vad;

use anyhow::{anyhow, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};
use std::{
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

/// Bu kadar saniyeden uzun kayıt kesilir (bellek ve yanlışlıkla açık kalan mikrofon için).
pub const MAX_SECONDS: usize = 60;

pub struct Captured {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u16,
}

type Setup = (cpal::Stream, Arc<Mutex<Vec<f32>>>, u32, u16);

pub struct Recording {
    stop: mpsc::Sender<()>,
    join: JoinHandle<Result<Captured>>,
}

/// Varsayılan mikrofondan kayda başlar. Akış ayrı iş parçacığında yaşar (bazı platformlarda `Send` değil).
pub fn start() -> Result<Recording> {
    let (stop, stop_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
    let join = std::thread::spawn(move || -> Result<Captured> {
        let setup = (|| -> Result<Setup> {
            let dev = cpal::default_host()
                .default_input_device()
                .ok_or_else(|| anyhow!("mikrofon bulunamadı"))?;
            let cfg = dev.default_input_config()?;
            let (rate, ch, fmt) = (cfg.sample_rate(), cfg.channels(), cfg.sample_format());
            let buf: Arc<Mutex<Vec<f32>>> = Default::default();
            let cap = MAX_SECONDS * rate as usize * ch as usize;
            let b = buf.clone();
            let push = move |it: &mut dyn Iterator<Item = f32>| {
                let mut v = b.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if v.len() < cap {
                    v.extend(it);
                }
            };
            let err = |e| eprintln!("ses akışı hatası: {e}");
            let stream = match fmt {
                SampleFormat::F32 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[f32], _| push(&mut d.iter().copied()),
                    err,
                    None,
                )?,
                SampleFormat::I16 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[i16], _| push(&mut d.iter().map(|s| *s as f32 / 32768.0)),
                    err,
                    None,
                )?,
                SampleFormat::U16 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[u16], _| {
                        push(&mut d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0))
                    },
                    err,
                    None,
                )?,
                f => return Err(anyhow!("desteklenmeyen örnek biçimi: {f:?}")),
            };
            stream.play()?;
            Ok((stream, buf, rate, ch))
        })();
        match setup {
            Err(e) => {
                let _ = ready_tx.send(Err(anyhow!("{e}")));
                Err(e)
            }
            Ok((stream, buf, rate, channels)) => {
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv(); // durdurma sinyali ya da gönderici düşünce
                drop(stream);
                let samples = std::mem::take(
                    &mut *buf
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                );
                Ok(Captured {
                    samples,
                    rate,
                    channels,
                })
            }
        }
    });
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| anyhow!("mikrofon açılamadı (zaman aşımı)"))??;
    Ok(Recording { stop, join })
}

impl Recording {
    pub fn stop(self) -> Result<Captured> {
        let _ = self.stop.send(());
        self.join
            .join()
            .map_err(|_| anyhow!("kayıt iş parçacığı çöktü"))?
    }
}

/// Varsayılan bir giriş (mikrofon) aygıtı var mı.
pub fn has_input() -> bool {
    cpal::default_host().default_input_device().is_some()
}

fn dev_name(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|x| x.name().to_string())
}

/// Giriş (mikrofon) aygıtı adları.
pub fn input_devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|d| d.filter_map(|d| dev_name(&d)).collect())
        .unwrap_or_default()
}

/// Sürekli dinleme: 16 kHz tek kanal örnek parçaları kanaldan akar. Düşürülünce akış kapanır.
pub struct Listener {
    stop: mpsc::Sender<()>,
    join: Option<JoinHandle<()>>,
    /// Akış hata geri çağrısı (aygıt çıkarıldı, ses sunucusu yeniden başladı...) çalıştı mı.
    lost: Arc<std::sync::atomic::AtomicBool>,
}

impl Listener {
    /// Akış hata bildirdiyse `true`: aygıt gitmiştir, yeniden açmak gerekir.
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// `device`: ad (boşsa varsayılan; `VYRA_MIC` ortam değişkeni ayarı geçersiz kılar, testler için).
pub fn listen(device: Option<&str>) -> Result<(Listener, mpsc::Receiver<Vec<f32>>)> {
    let want = std::env::var("VYRA_MIC")
        .ok()
        .or_else(|| device.map(String::from))
        .filter(|d| !d.is_empty());
    let (stop, stop_rx) = mpsc::channel::<()>();
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
    let lost: Arc<std::sync::atomic::AtomicBool> = Default::default();
    let lost2 = lost.clone();
    let join = std::thread::spawn(move || {
        let setup = (|| -> Result<cpal::Stream> {
            let host = cpal::default_host();
            let dev = match &want {
                Some(n) => host
                    .input_devices()?
                    .find(|d| dev_name(d).is_some_and(|x| x == *n))
                    .ok_or_else(|| anyhow!("mikrofon bulunamadı: {n}"))?,
                None => host
                    .default_input_device()
                    .ok_or_else(|| anyhow!("mikrofon bulunamadı"))?,
            };
            let cfg = dev.default_input_config()?;
            let (rate, ch, fmt) = (
                cfg.sample_rate() as f64,
                cfg.channels() as usize,
                cfg.sample_format(),
            );
            let mut rs = Resampler::new(rate, ch);
            let mut push = move |it: &mut dyn Iterator<Item = f32>| {
                let v: Vec<f32> = rs.feed(&it.collect::<Vec<_>>());
                if !v.is_empty() {
                    let _ = tx.send(v);
                }
            };
            let lost_cb = lost2.clone();
            // Kopan akış poll döngüsünde aynı hatayı saniyede binlerce kez verir: yalnız ilkini yaz.
            let err = move |e| {
                if !lost_cb.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    eprintln!("ses akışı hatası: {e}");
                }
            };
            let stream = match fmt {
                SampleFormat::F32 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[f32], _| push(&mut d.iter().copied()),
                    err,
                    None,
                )?,
                SampleFormat::I16 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[i16], _| push(&mut d.iter().map(|s| *s as f32 / 32768.0)),
                    err,
                    None,
                )?,
                SampleFormat::U16 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[u16], _| {
                        push(&mut d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0))
                    },
                    err,
                    None,
                )?,
                f => return Err(anyhow!("desteklenmeyen örnek biçimi: {f:?}")),
            };
            stream.play()?;
            Ok(stream)
        })();
        match setup {
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
            Ok(stream) => {
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv(); // düşürülene kadar yaşa
                drop(stream);
            }
        }
    });
    ready_rx
        .recv()
        .map_err(|_| anyhow!("ses iş parçacığı başlamadı"))??;
    Ok((
        Listener {
            stop,
            join: Some(join),
            lost,
        },
        rx,
    ))
}

/// Akışlı çok kanaldan 16 kHz tek kanala dönüştürücü (Lanczos-3 pencereli sinc alçak geçiren süzgeç).
/// Örnekleme oranı düşerken (ör. 48 kHz → 16 kHz) 0–7 kHz konuşma bandını ve ünsüzleri bozmadan korur,
/// 8 kHz üstündeki örtüşmeyi (aliasing) bastırır ve parça sınırlarında sıfır örnek kaybıyla faz sürekliliği sağlar.
struct Resampler {
    ch: usize,
    step: f64,
    /// `tail` başından itibaren bir sonraki çıkış örneğinin kesirli konumu.
    pos: f64,
    /// Alçak geçiren sinc çekirdek yarıçapı (giriş örneği cinsinden; 48 kHz → 16 kHz için 9 örnek).
    radius: usize,
    tail: Vec<f32>,
    carry: Vec<f32>,
}

impl Resampler {
    fn new(rate: f64, ch: usize) -> Self {
        let step = (rate / 16_000.0).max(0.01);
        // Lanczos-3 çekirdeği: 3 çıkış örneği genişliğinde; aşağı örneklemede kesim frekansı 8 kHz.
        let radius = if (step - 1.0).abs() < 1e-6 {
            0
        } else {
            (3.0 * step.max(1.0)).ceil() as usize
        };
        Self {
            ch: ch.max(1),
            step,
            pos: 0.0,
            radius,
            tail: vec![],
            carry: vec![],
        }
    }

    fn feed(&mut self, interleaved: &[f32]) -> Vec<f32> {
        self.carry.extend_from_slice(interleaved);
        let frames = self.carry.len() / self.ch;
        if frames == 0 {
            return vec![];
        }
        let new: Vec<f32> = (0..frames)
            .map(|i| {
                self.carry[i * self.ch..(i + 1) * self.ch]
                    .iter()
                    .sum::<f32>()
                    / self.ch as f32
            })
            .collect();
        self.carry.drain(..frames * self.ch);

        if self.radius == 0 {
            return new;
        }

        let mut mono = std::mem::take(&mut self.tail);
        mono.extend(new);
        let r = self.radius;
        let len = mono.len();
        let inv_scale = 1.0 / self.step.max(1.0);
        let a = 3.0f64;

        let mut out = Vec::with_capacity((len as f64 / self.step) as usize + 2);
        let mut p = self.pos;
        // Çıkış örneği üretmek için sağında en az `r` giriş örneği olmalı (tam simetrik Lanczos penceresi).
        while p + r as f64 <= (len as f64 - 1.0) {
            let center = p.floor() as isize;
            let lo = (center - r as isize + 1).max(0) as usize;
            let hi = ((center + r as isize) as usize).min(len - 1);
            let mut sum = 0.0f64;
            let mut wsum = 0.0f64;
            for (idx, &sample) in mono.iter().enumerate().take(hi + 1).skip(lo) {
                let d = (p - idx as f64) * inv_scale;
                let w = lanczos(d, a);
                sum += sample as f64 * w;
                wsum += w;
            }
            out.push(if wsum.abs() > 1e-12 {
                (sum / wsum) as f32
            } else {
                0.0
            });
            p += self.step;
        }

        // Bir sonraki çağrıda `p` noktası için sol komşuluk `floor(p) - r + 1` gerekir; öncesini at.
        let keep_from = (p.floor() as isize - r as isize + 1).max(0) as usize;
        let keep_from = keep_from.min(len);
        self.pos = p - keep_from as f64;
        self.tail = mono[keep_from..].to_vec();
        out
    }
}

#[inline]
fn lanczos(x: f64, a: f64) -> f64 {
    let ax = x.abs();
    if ax < 1e-9 {
        1.0
    } else if ax >= a {
        0.0
    } else {
        let px = std::f64::consts::PI * x;
        let pxa = px / a;
        (px.sin() / px) * (pxa.sin() / pxa)
    }
}

#[cfg(test)]
mod resample_tests {
    use super::*;

    #[test]
    fn oran_dogru_48k_stereo() {
        let mut r = Resampler::new(48_000.0, 2);
        let n: usize = (0..10).map(|_| r.feed(&vec![0.1; 4800 * 2]).len()).sum();
        assert!((15_980..=16_010).contains(&n), "{n}");
    }

    #[test]
    fn kucuk_parcalarda_ornek_kaybi_ve_tikirti_yok() {
        // Gerçek PipeWire/ALSA akışı (128 ve 256 karelik küçük parçalar): tek parça akışla birebir örtüşmeli!
        let total = 48_000usize;
        let wave: Vec<f32> = (0..total)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut r_big = Resampler::new(48_000.0, 1);
        let y_big = r_big.feed(&wave);

        for chunk_sz in [64usize, 128, 256, 333, 480] {
            let mut r_small = Resampler::new(48_000.0, 1);
            let mut y_small = Vec::new();
            for c in wave.chunks(chunk_sz) {
                y_small.extend(r_small.feed(c));
            }
            assert_eq!(y_small.len(), y_big.len(), "chunk={chunk_sz} uzunluk farkı");
            let max_diff = y_small
                .iter()
                .zip(y_big.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_diff < 1e-5,
                "chunk={chunk_sz} faz/tıkırtı farkı={max_diff}"
            );
        }
    }

    #[test]
    fn yuksek_frekans_bastirilir_konusma_bandi_korunur() {
        let amp = |hz: f32| {
            let mut r = Resampler::new(48_000.0, 1);
            let x: Vec<f32> = (0..48_000)
                .map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / 48_000.0).sin())
                .collect();
            let y = r.feed(&x);
            y[200..].iter().fold(0f32, |m, v| m.max(v.abs()))
        };
        assert!(amp(1_000.0) > 0.98, "1kHz={}", amp(1_000.0));
        assert!(amp(5_000.0) > 0.92, "5kHz={}", amp(5_000.0));
        assert!(amp(20_000.0) < 0.05, "20kHz={}", amp(20_000.0));
    }
}
