//! Yerel konuşma tanıma (whisper.cpp). Ses hiçbir yere gönderilmez.
use anyhow::{anyhow, Result};
use std::sync::Mutex;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

/// Bir parçanın "konuşma yok" olasılığı bunu aşarsa o parça atılır (Whisper'ın gürültüde uydurduğu metin).
const NO_SPEECH_MAX: f32 = 0.6;

pub struct Transcriber {
    ctx: WhisperContext,
    /// Her tanımada yeniden kurulmasın (model boyutuna göre yüzlerce ms tutar); tanıma zaten sıralıdır.
    state: Mutex<WhisperState>,
    gpu: bool,
}

/// Dile, kullanıcının uyanma sözüne ve bu bilgisayarın dinamik kelime listesine (kurulu/dock uygulamaları,
/// açık pencereler, kalıcı hafıza kişi/terimleri) göre Whisper ipucu oluşturur.
fn build_prompt(lang: Option<&str>, wake: &str, extra_vocab: &[String]) -> String {
    let w = wake.trim();
    let w = if w.is_empty() { "Hey Vyra" } else { w };
    let base = match lang {
        Some("tr") => format!(
            "{w}, saat kaç? {w}, Spotify, Discord, YouTube, Zen Browser, WhatsApp, Steam, Google, Chrome. Şarkıyı geç, sesi kıs, sesi yüzde 25 yap, yüzde 50, videoyu durdur, profile tıkla, kapat, mesaj yaz."
        ),
        Some("en") => format!(
            "{w}, what time is it? {w}, Spotify, Discord, YouTube, Zen Browser, WhatsApp, Steam, Google, Chrome. Skip song, volume down, pause video."
        ),
        Some("de") => format!(
            "{w}, wie spät ist es? {w}, Spotify, Discord, YouTube, Zen Browser, WhatsApp, Steam, Google, Chrome. Lied überspringen, leiser, pausieren."
        ),
        Some("fr") => format!(
            "{w}, quelle heure est-il ? {w}, Spotify, Discord, YouTube, Zen Browser, WhatsApp, Steam, Google, Chrome. Chanson suivante, baisser le son."
        ),
        Some("es") => format!(
            "{w}, ¿qué hora es? {w}, Spotify, Discord, YouTube, Zen Browser, WhatsApp, Steam, Google, Chrome. Siguiente canción, bajar volumen."
        ),
        _ => format!("{w}. Zen Browser, Google, YouTube, Spotify, Discord, WhatsApp, Chrome."),
    };
    let extras: Vec<&str> = extra_vocab
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(24)
        .collect();
    if extras.is_empty() {
        base
    } else {
        format!("{base} {}.", extras.join(", "))
    }
}

const PROMPT_WORDS: &[&str] = &[
    "hey",
    "vyra",
    "türkçe",
    "komutlar",
    "commands",
    "befehle",
    "commandes",
    "comandos",
    "zen",
    "browser",
    "google",
    "youtube",
    "spotify",
    "discord",
    "chrome",
    "whatsapp",
    "steam",
    "şarkıyı",
    "geç",
    "sesi",
    "kıs",
    "videoyu",
    "durdur",
    "pencereyi",
    "aç",
    "mesaj",
    "yaz",
    "skip",
    "song",
    "volume",
    "down",
    "pause",
    "video",
    "open",
    "window",
    "lied",
    "überspringen",
    "leiser",
    "pausieren",
    "chanson",
    "suivante",
    "baisser",
    "le",
    "son",
    "siguiente",
    "canción",
    "bajar",
    "volumen",
    "pausar",
];

impl Transcriber {
    pub fn load(model: &std::path::Path) -> Result<Self> {
        let p = model
            .to_str()
            .ok_or_else(|| anyhow!("model yolu geçersiz"))?;
        let mut cp = WhisperContextParameters::default();
        // `gpu` derlemesinde ekran kartı (kart yoksa whisper.cpp işlemciye düşer). whisper-rs bunu kendi
        // gpu özelliği açık değilse kapalı başlatır.
        let use_gpu = cfg!(feature = "gpu") && std::env::var_os("VYRA_CPU").is_none();
        cp.use_gpu(use_gpu);
        if use_gpu {
            cp.flash_attn(true);
        }
        let ctx = WhisperContext::new_with_params(p, cp)
            .map_err(|e| anyhow!("model yüklenemedi ({}): {e}", model.display()))?;
        let state = ctx.create_state().map_err(|e| anyhow!("{e}"))?;
        let t = Self {
            ctx,
            state: Mutex::new(state),
            gpu: use_gpu,
        };
        // Ekran kartı ilk çalıştırmada programlarını derler (~5 sn): bunu yüklemede yap, ilk komut beklemesin.
        if use_gpu {
            let noise: Vec<f32> = (0..16_000)
                .map(|i| ((i * 7919 % 200) as f32 - 100.0) * 1e-4)
                .collect();
            let _ = t.transcribe(&noise, Some("tr"));
        }
        Ok(t)
    }

    /// `pcm`: 16 kHz tek kanallı f32. `lang`: "tr", "en"... veya `None` (otomatik algıla).
    pub fn transcribe(&self, pcm: &[f32], lang: Option<&str>) -> Result<String> {
        self.transcribe_with_wake(pcm, lang, "Hey Vyra")
    }

    /// Kullanıcının özel uyanma sözünü (`wake`) diline uygun Whisper ipucuna yerleştirerek metne çevirir.
    pub fn transcribe_with_wake(
        &self,
        pcm: &[f32],
        lang: Option<&str>,
        wake: &str,
    ) -> Result<String> {
        self.transcribe_with_context(pcm, lang, wake, &[])
    }

    /// Kullanıcının uyanma sözü ve dinamik makine/hafıza sözlüğüyle (`extra_vocab`) metne çevirir.
    pub fn transcribe_with_context(
        &self,
        pcm: &[f32],
        lang: Option<&str>,
        wake: &str,
        extra_vocab: &[String],
    ) -> Result<String> {
        let _ = &self.ctx;
        // Kısık ama gerçek konuşmayı nazikçe dengeler (en çok 4× kazanç; sessizlik/gürültü şişirilmez).
        let norm_buf;
        let pcm = {
            let peak = pcm.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
            if (0.015..0.35).contains(&peak) {
                let gain = (0.55 / peak).min(4.0);
                norm_buf = pcm
                    .iter()
                    .map(|&s| (s * gain).clamp(-0.98, 0.98))
                    .collect::<Vec<f32>>();
                &norm_buf[..]
            } else {
                pcm
            }
        };
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // GPU'da 4 katmanlı turbo çözücüde beam=3 neredeyse aynı sürede Türkçe ek/ünlü doğruluğunu artırır;
        // CPU'da hız için greedy kullanılır.
        let strategy = if self.gpu && std::env::var_os("VYRA_GREEDY").is_none() {
            SamplingStrategy::BeamSearch {
                beam_size: 3,
                patience: -1.0,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut p = FullParams::new(strategy);
        p.set_language(lang);
        p.set_translate(false);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_n_threads(threads());
        // Önceki cümlenin metni ipucu olarak taşınmasın: gürültüde eski cümleyi tekrar etmenin ana yolu.
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_suppress_nst(true); // [müzik], (alkış), ♪ gibi konuşma dışı simgeler
                                  // Sık geçen özel adlar + kullanıcının uyanma sözü + makine/hafıza dinamik sözlüğü:
                                  // Whisper kendi dilinde o özel adları ("Herdr", "Claude", "Dock" vb.) doğru yazsın.
        let prompt;
        if std::env::var_os("VYRA_NO_PROMPT").is_none() {
            prompt = build_prompt(lang, wake, extra_vocab);
            p.set_initial_prompt(&prompt);
        }
        // Sıcaklık geri dönüşü kapalı: tek geçiş, kararlı çıktı.
        p.set_temperature_inc(0.0);
        // Döngüye giren çözüm ("X. X. X. X.") sesin süresiyle sınırlı kalsın: sn başına en çok 15 jeton.
        p.set_max_tokens((pcm.len() / 16_000 * 15 + 24) as i32);
        // ÖNEMLİ: GPU'da TAM 1500 audio_ctx kullanılır! large-v3-turbo 30 sn konumsal kodlamayla eğitildiği
        // için kırpılmış audio_ctx Türkçede ciddi kelime bozulmasına ("Saat"→"Sat", "YouTube'u"→"Yotubeu") yol açar.
        // Yalnız CPU'da (GPU yokken) hız için kırpılır.
        if !self.gpu && std::env::var_os("VYRA_FULL_CTX").is_none() {
            let ctx = (pcm.len() / 320 + 400).clamp(500, 1500) as i32;
            if ctx < 1500 {
                p.set_audio_ctx(ctx);
            }
        }
        st.full(p, pcm)
            .map_err(|e| anyhow!("tanıma başarısız: {e}"))?;
        let debug = std::env::var_os("VYRA_DEBUG_STT").is_some();
        let mut out = vec![];
        for s in st.as_iter() {
            let (txt, ns) = (s.to_string(), s.no_speech_probability());
            // Ortalama kelime güveni: arka plandaki anlaşılmaz sesten uydurulan cümleler düşük çıkar.
            let probs: Vec<f32> = (0..s.n_tokens())
                .filter_map(|i| s.get_token(i))
                .filter(|t| {
                    t.to_str_lossy()
                        .is_ok_and(|x| !x.starts_with("[_") && !x.starts_with("<|"))
                })
                .map(|t| t.token_probability())
                .collect();
            let conf = if probs.is_empty() {
                0.0
            } else {
                probs.iter().sum::<f32>() / probs.len() as f32
            };
            if debug {
                eprintln!("[stt] no_speech={ns:.2} güven={conf:.2} {txt:?}");
            }
            // Çok net insan konuşmasında (Silero geçti + no_speech <= 0.20) kısa özel uyanma sözleri
            // ("Cano." gibi tek kelimeli adlar) düşük sözlük olasılığı yüzünden yutulmasın.
            let min_conf = if ns <= 0.20 && txt.split_whitespace().count() <= 2 {
                0.28
            } else {
                MIN_CONF
            };
            if ns <= NO_SPEECH_MAX && conf >= min_conf {
                out.push(txt);
            }
        }
        Ok(dedupe(out.join(" ").trim()))
    }
}

/// Ölçüm (Ryzen 5 5600, 6 çekirdek/12 iş parçacığı): turbo 12 iş parçacığıyla ~%12 hızlı, small'da fark yok.
/// `VYRA_THREADS` ile geçersiz kılınır.
fn threads() -> i32 {
    std::env::var("VYRA_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(16) as i32
        })
}

/// Silero VAD (whisper.cpp'nin kendi uygulaması): cümlenin gerçekten insan sesi içerip içermediğini söyler.
/// Enerji tabanlı ön kapı (vyra-audio) ucuzdur ama klavye, klima, video sesi gibi şeylerden ayırt edemez.
pub struct SpeechGate(Mutex<WhisperVadContext>);

/// Bu ortalama güvenin altındaki cümle atılır (Silero zaten insan sesini doğruladı; 0,38 kısa özel
/// uyanma sözlerinin "Cano" vb. yutulmasını önlerken anlamsız gürültü uydurmalarını eler).
const MIN_CONF: f32 = 0.38;

const MIN_SPEECH_CS: f32 = 16.0; // 160 ms: kısa tek kelimeli uyanma sözü ("Cano") geçsin
const PAD_SAMPLES: usize = 16_000 / 5; // 200 ms: kelime başı/sonu ünsüzleri kesilmesin

impl SpeechGate {
    pub fn load(model: &std::path::Path) -> Result<Self> {
        let p = model
            .to_str()
            .ok_or_else(|| anyhow!("model yolu geçersiz"))?;
        let mut cp = WhisperVadContextParams::new();
        cp.set_n_threads(2);
        cp.set_use_gpu(false);
        let c = WhisperVadContext::new(p, cp)
            .map_err(|e| anyhow!("ses algılama modeli yüklenemedi ({}): {e}", model.display()))?;
        Ok(Self(Mutex::new(c)))
    }

    /// Konuşma içeren aralığı (baş ve sondaki gürültü/sessizlik kırpılmış) döndürür; konuşma yoksa `None`.
    /// Kırpma Whisper'ın işini de kısaltır.
    pub fn speech(&self, pcm: &[f32]) -> Result<Option<Vec<f32>>> {
        let mut p = WhisperVadParams::new();
        p.set_threshold(0.5);
        p.set_min_speech_duration(150);
        p.set_min_silence_duration(300); // kelimeler arası nefes tek konuşma sayılsın
        p.set_speech_pad(60);
        let mut c = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let segs = c
            .segments_from_samples(p, pcm)
            .map_err(|e| anyhow!("ses algılama başarısız: {e}"))?;
        let (mut first, mut last, mut total) = (f32::MAX, 0f32, 0f32);
        for s in segs.into_iter() {
            first = first.min(s.start);
            last = last.max(s.end);
            total += s.end - s.start;
        }
        if total < MIN_SPEECH_CS {
            return Ok(None);
        }
        let to = |cs: f32| (cs * 160.0) as usize; // 1 cs = 160 örnek @16 kHz
        let a = to(first).saturating_sub(PAD_SAMPLES);
        let b = (to(last) + PAD_SAMPLES).min(pcm.len());
        Ok(Some(pcm[a.min(b)..b].to_vec()))
    }
}

/// Art arda tekrarlanan cümleleri (tekli, ikili ve üçlü döngüler) teke indirir:
/// Whisper "A. B. A. B. A. B." gibi döngülere girebiliyor.
fn dedupe(text: &str) -> String {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let mut parts: Vec<(&str, String)> = vec![];
    for part in text.split_inclusive(['.', '?', '!', '。', '？', '！', ',', '，']) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let n = norm(p);
        if !n.is_empty() && parts.last().is_some_and(|(_, ln)| *ln == n) {
            continue;
        }
        parts.push((p, n));
    }
    // 2'li ve 3'lü ardışık tekrar bloklarını da temizle ("A. B. A. B." → "A. B.").
    for span in [2usize, 3] {
        let mut i = 0;
        while i + span * 2 <= parts.len() {
            let same = (0..span)
                .all(|k| !parts[i + k].1.is_empty() && parts[i + k].1 == parts[i + span + k].1);
            if same {
                parts.drain(i + span..i + span * 2);
            } else {
                i += 1;
            }
        }
    }
    let s: String = parts
        .into_iter()
        .map(|(p, _)| p)
        .collect::<Vec<_>>()
        .join(" ");
    s.trim_end_matches([',', '，']).to_string()
}

/// Whisper'ın sessizlik/gürültüde uydurduğu bilinen cümleler ve çok kısa çıktılar: ekran eylemine
/// dönüşmesin diye atılır (sürekli açık mikrofonda önemli). `lang`: ayarlı dil ("tr"...) ya da `None`.
pub fn is_hallucination(text: &str, lang: Option<&str>) -> bool {
    is_hallucination_with_wake(text, lang, "Hey Vyra")
}

/// Özel uyanma sözü ipucuyla birlikte uydurma süzgeci.
pub fn is_hallucination_with_wake(text: &str, lang: Option<&str>, wake: &str) -> bool {
    is_hallucination_with_context(text, lang, wake, &[])
}

/// Özel uyanma sözü ve dinamik makine/hafıza sözlüğü ipucuyla birlikte uydurma süzgeci.
pub fn is_hallucination_with_context(
    text: &str,
    lang: Option<&str>,
    wake: &str,
    extra_vocab: &[String],
) -> bool {
    let t: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let words: Vec<&str> = t.split_whitespace().collect();
    let wake_clean: String = wake
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let wake_words: Vec<&str> = wake_clean.split_whitespace().collect();
    let extra_words: Vec<String> = extra_vocab
        .iter()
        .flat_map(|s| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || c.is_whitespace())
                .collect::<String>()
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    // İpucu yankısı: tüm kelimeler yalnız ipucu/uyanma/sözlük listesindense VE
    // (en az 3 marka/sözlük terimi varsa ya da komut fiili olmadan en az 2 marka/sözlük terimi sıralanmışsa) at.
    // Gerçek komutlar ("Cano, Zen Browser aç", "Cano, Herdr aç", "Cano, şarkıyı geç") ASLA atılmaz!
    const BRANDS: &[&str] = &[
        "google", "youtube", "spotify", "discord", "chrome", "whatsapp", "steam", "zen", "browser",
    ];
    const VERBS: &[&str] = &[
        "aç",
        "kapat",
        "yaz",
        "geç",
        "kıs",
        "durdur",
        "open",
        "skip",
        "pause",
        "überspringen",
        "leiser",
        "pausieren",
        "baisser",
        "bajar",
        "pausar",
    ];
    let has_verb = words.iter().any(|w| VERBS.contains(w));
    let vocab_hits = words
        .iter()
        .filter(|w| BRANDS.contains(w) || extra_words.iter().any(|e| e == **w))
        .count();
    let all_from_prompt = words.iter().all(|w| {
        PROMPT_WORDS.contains(w) || wake_words.contains(w) || extra_words.iter().any(|e| e == *w)
    });
    if words.len() >= 3 && all_from_prompt && (vocab_hits >= 3 || (vocab_hits >= 2 && !has_verb)) {
        return true; // ipucunun marka/sözlük listesi yankısı
    }
    let t = words.join(" ");
    const JUNK: &[&str] = &[
        "altyazı mk",
        "altyazı",
        "izlediğiniz için teşekkürler",
        "izlediğiniz için teşekkür ederim",
        "teşekkürler",
        "teşekkür ederim",
        "iyi seyirler",
        "abone olmayı unutmayın",
        "müzik",
        "alkış",
        "gülüşmeler",
        "sessizlik",
        "öksürük",
        "thanks for watching",
        "thank you for watching",
        "thank you so much",
        "thank you",
        "thanks",
        "one of them",
        "see you",
        "see you in",
        "see you soon",
        "you",
        "bye",
        "music",
        "applause",
        "laughter",
        "silence",
        "subtitles by the amaraorg community",
        "tr altyazı",
    ];
    // Çince/Japonca/Korecede iki harf tam bir komut olabilir ("暂停" = duraklat).
    let min = if t.chars().any(|c| c as u32 >= 0x3040) {
        2
    } else {
        3
    };
    if t.chars().count() < min || JUNK.contains(&t.as_str()) || t.starts_with("altyazı") {
        return true;
    }
    // Whisper'ın altyazı eğitim verisinden ezberlediği, sessizlikte/gürültüde çıkan kalıplar (çok dilli).
    // Yalnız tam kalıplar: "Untertitel einschalten", "打开字幕", "kanala abone ol" gerçek komuttur, atılmamalı.
    const JUNK_PARTS: &[&str] = &[
        "amaraorg",
        "amara org",
        "untertitel im auftrag",
        "untertitelung des",
        "субтитры сделал",
        "субтитры создавал",
        "редактор субтитров",
        "продолжение следует",
        "sous titres réalisés",
        "soustitres réalisés",
        "字幕由",
        "字幕志愿者",
        "ご視聴ありがとう",
        "请不吝点赞",
        "請不吝點贊",
        "시청해주셔서 감사합니다",
        "구독과 좋아요",
        "شكرا للمشاهدة",
        "ترجمة نانسي قنقر",
        "gracias por ver el video",
        "obrigado por assistir",
        "grazie per la visione",
        "merci davoir regardé",
        "danke fürs zuschauen",
        "dziękuję za uwagę",
        "thanks for watching",
        "please subscribe",
        "спасибо за просмотр",
    ];
    if JUNK_PARTS.iter().any(|p| t.contains(p)) {
        return true;
    }
    // Kelime içinde döngü: "toh-uh-uh-uh-uh-uh" (tire atılınca tek kelime), "hahahahahaha".
    let flat: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    for unit in 1..=3 {
        let run = flat.windows(unit).enumerate().any(|(i, w)| {
            (1..6).all(|k| {
                flat.get(i + k * unit..i + (k + 1) * unit)
                    .is_some_and(|x| x == w)
            })
        });
        if run && flat.len() >= unit * 6 && !flat.iter().all(|c| (*c as u32) >= 0x3040) {
            return true;
        }
    }
    // Döngüye girmiş çıktı: "a a a a a a" ya da aynı iki kelimenin tekrarı
    let uniq: std::collections::HashSet<_> = words.iter().collect();
    if words.len() >= 6 && uniq.len() * 4 <= words.len() {
        return true;
    }
    // Seçili dilin yazı sistemi dışındaki metin (Türkçe seçiliyken Çince, Rusça seçiliyken Japonca...)
    // gürültüden uydurmadır. Bütün Whisper dillerinde (`vyra_core::langs`).
    lang.is_some_and(|l| !vyra_core::langs::script_ok(&t, l))
}

/// Herhangi bir örnekleme hızı ve kanal sayısını 16 kHz tek kanala çevirir (doğrusal ara değerleme).
pub fn to_16k_mono(samples: &[f32], rate: u32, channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    let mono: Vec<f32> = samples
        .chunks(ch)
        .map(|f| f.iter().sum::<f32>() / f.len() as f32)
        .collect();
    if rate == 16_000 || mono.is_empty() {
        return mono;
    }
    let n = (mono.len() as u64 * 16_000 / rate as u64) as usize;
    (0..n)
        .map(|i| {
            let pos = i as f64 * rate as f64 / 16_000.0;
            let (a, f) = (pos as usize, pos.fract() as f32);
            let b = (a + 1).min(mono.len() - 1);
            mono[a.min(mono.len() - 1)] * (1.0 - f) + mono[b] * f
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uydurma_cumleler_atilir_gercek_komut_kalir() {
        for j in [
            "Altyazı M.K.",
            "İzlediğiniz için teşekkürler.",
            " Thank you. ",
            "ok",
            "",
        ] {
            assert!(is_hallucination(j, Some("tr")), "{j}");
        }
        for g in [
            "YouTube'u aç",
            "Sağ üstteki düğmeye tıkla",
            "Teşekkürler, şimdi dosyayı kaydet",
        ] {
            assert!(!is_hallucination(g, Some("tr")), "{g}");
        }
    }

    #[test]
    fn dongu_ve_yanlis_yazi_sistemi_atilir() {
        assert!(is_hallucination("hı hı hı hı hı hı hı", Some("tr")));
        assert!(
            is_hallucination("Google, YouTube, Spotify, Discord, Chrome.", Some("tr")),
            "ipucu yankısı"
        );
        assert!(
            !is_hallucination("Spotify.", Some("tr")),
            "tek marka adı gerçek söz olabilir"
        );
        assert!(is_hallucination("Google YouTube Spotify", Some("tr")));
        assert!(
            is_hallucination(
                "Hey Vyra. Google, YouTube, Spotify, Discord, Chrome.",
                Some("tr")
            ),
            "ipucu yankısı isimle"
        );
        assert!(!is_hallucination("Hey Vyra, saat kaç?", Some("tr")));
        assert!(
            !is_hallucination("Hey Vyra, şarkıyı geç.", Some("tr")),
            "gerçek medya komutu ipucu yankısı sayılmamalı"
        );
        assert!(
            !is_hallucination("Hey Vyra, sesi kıs.", Some("tr")),
            "gerçek ses komutu atılmamalı"
        );
        assert!(!is_hallucination("Hey Vyra, videoyu durdur.", Some("tr")));
        assert!(
            !is_hallucination_with_wake("Cano.", Some("tr"), "Cano"),
            "tek kelimeli özel uyanma sözü"
        );
        assert!(
            !is_hallucination_with_wake("Cano, şarkıyı geç.", Some("tr"), "Cano"),
            "özel uyanma sözü + komut"
        );
        assert!(!is_hallucination_with_wake(
            "Cano, Spotify aç.",
            Some("tr"),
            "Cano"
        ));
        assert!(
            !is_hallucination_with_wake("Cano, Zen Browser aç.", Some("tr"), "Cano"),
            "iki kelimeli uygulama + fiil atılmamalı"
        );
        assert!(!is_hallucination_with_wake(
            "Cano, sesi kıs.",
            Some("tr"),
            "Cano"
        ));
        let dyn_vocab = vec![
            "Herdr".to_string(),
            "Claude".to_string(),
            "Dock".to_string(),
        ];
        assert!(!is_hallucination_with_context(
            "Cano, Herdr aç.",
            Some("tr"),
            "Cano",
            &dyn_vocab
        ));
        assert!(!is_hallucination_with_context(
            "Ekrana Claude yazar mısın?",
            Some("tr"),
            "Cano",
            &dyn_vocab
        ));
        assert!(
            is_hallucination_with_context("Herdr, Claude, Dock.", Some("tr"), "Cano", &dyn_vocab),
            "dinamik sözlük yankısı atılır"
        );
        assert!(
            is_hallucination("Toh-uh-uh-uh-uh-uh-uh-uh-uh-uh.", Some("fr")),
            "kelime içi döngü"
        );
        assert!(!is_hallucination("Mississippi nehrini aç", Some("tr")));
        assert!(is_hallucination(
            "Sous-titres réalisés par la communauté d'Amara.org",
            Some("fr")
        ));
        assert!(is_hallucination(
            "Untertitel im Auftrag des ZDF, 2021",
            Some("de")
        ));
        assert!(is_hallucination("Продолжение следует...", Some("ru")));
        assert!(is_hallucination("ご視聴ありがとうございました", Some("ja")));
        assert!(
            is_hallucination("Субтитры сделал DimaTorzok", None),
            "dil otomatikken de"
        );
        assert!(
            is_hallucination("Продолжение", Some("ja")),
            "Japonca seçiliyken Kiril"
        );
        assert!(!is_hallucination("Открой браузер, пожалуйста", Some("ru")));
        assert!(!is_hallucination("YouTubeを開いてください", Some("ja")));
        assert!(!is_hallucination("افتح متصفح كروم من فضلك", Some("ar")));
        assert!(!is_hallucination("Öffne bitte den Browser", Some("de")));
        assert!(
            !is_hallucination("Untertitel einschalten", Some("de")),
            "gerçek komut"
        );
        assert!(!is_hallucination("打开字幕", Some("zh")));
        assert!(
            !is_hallucination("暂停", Some("zh")),
            "iki harflik Çince komut"
        );
        assert!(!is_hallucination(
            "YouTube'da bu kanala abone ol",
            Some("tr")
        ));
        assert!(!is_hallucination("YouTube'u aç", Some("tr")));
        assert!(is_hallucination("谢谢大家观看", Some("tr")));
        assert!(is_hallucination("Продолжение следует", Some("en")));
        // dil otomatikse (None) ya da gerçek Türkçe karakterlerde dokunma
        assert!(!is_hallucination("谢谢大家观看", None));
        assert!(!is_hallucination("Öğrenci güneşte ışık arıyor", Some("tr")));
        assert!(!is_hallucination("Dosyayı kaydet ve kapat", Some("tr")));
    }

    #[test]
    fn stereo_tek_kanala_iner() {
        assert_eq!(
            to_16k_mono(&[1.0, 0.0, 0.5, 0.5], 16_000, 2),
            vec![0.5, 0.5]
        );
    }

    #[test]
    fn yeniden_ornekleme_uzunlugu() {
        let s = vec![0.0f32; 48_000]; // 1 sn @ 48 kHz
        assert_eq!(to_16k_mono(&s, 48_000, 1).len(), 16_000);
        assert!(to_16k_mono(&[], 44_100, 1).is_empty());
    }

    #[test]
    fn sabit_sinyal_korunur() {
        let r = to_16k_mono(&vec![0.25f32; 44_100], 44_100, 1);
        assert!(r.iter().all(|v| (v - 0.25).abs() < 1e-6));
    }
}

#[cfg(test)]
mod dedupe_tests {
    #[test]
    fn tekrar_teke_iner() {
        assert_eq!(
            super::dedupe("Который час.  Который час.  Который час."),
            "Который час."
        );
        assert_eq!(
            super::dedupe("What time is it?  What time is it?"),
            "What time is it?"
        );
        assert_eq!(super::dedupe("Spotify, Spotify, H."), "Spotify, H.");
        assert_eq!(super::dedupe("Aç. Kapat."), "Aç. Kapat.");
        assert_eq!(super::dedupe("打开住我,打开住我,打开住我。"), "打开住我");
        assert_eq!(
            super::dedupe("Evet profili göster. Arkadaşlık isteği at. Evet profili göster. Arkadaşlık isteği at. Evet profili göster. Arkadaşlık isteği at."),
            "Evet profili göster. Arkadaşlık isteği at."
        );
    }
}
