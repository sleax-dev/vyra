//! Ses hattı: ayarlar, model indirme, sürekli dinleme (VAD) → yerel Whisper → ajan.
use crate::App;
use serde::Serialize;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use vyra_audio::vad::{Vad, VadEvent};
use vyra_core::LockExt;
use vyra_core::{ipc::data_dir, settings::Settings};
use vyra_setup::{download::download, models};

/// Sesli oturum boşta bu kadar kalırsa kapanır (açık unutulan mikrofon).
const IDLE_END: Duration = Duration::from_secs(5 * 60);

#[tauri::command]
pub fn get_settings() -> Settings {
    Settings::load()
}

static QUIET_CACHE: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);

pub fn invalidate_cache() {
    *QUIET_CACHE.lock_safe() = None;
}

#[tauri::command]
pub fn set_settings(s: Settings, st: State<'_, App>, app: AppHandle) -> Result<(), String> {
    let prev = Settings::load();
    s.save()?;
    invalidate_cache();
    // Mikrofon, yankı iptali, dil veya Whisper modeli değiştiyse ve dinleme açıksa anında yeni ayarla yeniden başlat.
    let voice_changed = prev.mic != s.mic
        || prev.echo_cancel != s.echo_cancel
        || prev.lang != s.lang
        || prev.model != s.model;
    if prev.echo_cancel && !s.echo_cancel {
        crate::aec::disable();
    }
    if voice_changed && st.voice.lock_safe().is_some() {
        st.voice.lock_safe().take();
        if let Err(e) = voice_start(st.clone(), app.clone()) {
            eprintln!("[vyra] ses ayarı sonrası yeniden başlatılamadı: {e}");
        }
    }
    // Model kademesi veya yönlendirme (Hafif/Orta/Ağır, Otomatik/Elle) değiştiyse çalışan ajana ANINDA uygula.
    let prev_model = prev.active_control_model();
    let next_model = s.active_control_model();
    let same_client = prev.client == s.client;
    if same_client && prev_model != next_model {
        if let (Some(agent), Some(m)) = (st.agent.lock_safe().clone(), next_model) {
            tauri::async_runtime::spawn(async move {
                if let Err(e) = agent.set_model(&m).await {
                    eprintln!("[vyra] canlı model değişimi başarısız ({m}): {e}");
                }
            });
        }
    }
    // Özel uyanma sözü değiştiyse arayüzü bilgilendir.
    if prev.wake_word() != s.wake_word() {
        let _ = app.emit("wake-changed", s.wake_word());
    }
    Ok(())
}

fn model_path(m: &models::Model) -> PathBuf {
    data_dir().join("models").join(m.file)
}

#[derive(Serialize)]
pub struct ModelInfo {
    id: &'static str,
    label: &'static str,
    size_mb: u64,
    license: &'static str,
    installed: bool,
}

#[tauri::command]
pub fn list_models() -> Vec<ModelInfo> {
    models::WHISPER
        .iter()
        .map(|m| ModelInfo {
            id: m.id,
            label: m.label,
            size_mb: m.size / 1_000_000,
            license: m.license,
            installed: model_path(m).is_file(),
        })
        .collect()
}

#[tauri::command]
pub fn list_mics() -> Vec<String> {
    vyra_audio::input_devices()
}

#[tauri::command]
pub fn aec_available() -> bool {
    crate::aec::is_available()
}

/// PipeWire WebRTC yankı iptalini (opt-in) açıp kapatır; dinleme açıksa anında yeni kaynağa geçer.
#[tauri::command]
pub fn set_echo_cancel(enabled: bool, st: State<'_, App>, app: AppHandle) -> Result<bool, String> {
    if enabled {
        crate::aec::enable()?;
    } else {
        crate::aec::disable();
    }
    let mut s = Settings::load();
    s.echo_cancel = enabled;
    s.save()?;
    if st.voice.lock_safe().is_some() {
        st.voice.lock_safe().take();
        if let Err(e) = voice_start(st, app) {
            eprintln!("[vyra] yankı iptali değişimi sonrası ses yeniden başlatılamadı: {e}");
        }
    }
    Ok(enabled)
}

/// Kullanıcı onayından sonra çağrılır; SHA-256 doğrulanır, ilerleme `model-progress` olayıyla gider.
/// Konuşma modeliyle birlikte küçük (0,9 MB) ses algılama modeli de iner; arayüz bunu açıkça söyler.
#[tauri::command]
pub async fn download_model(id: String, app: AppHandle) -> Result<(), String> {
    let m = models::find(&id).ok_or("bilinmeyen model")?;
    fetch(m, app.clone()).await?;
    fetch(&models::VAD, app).await.map(|_| ())
}

/// Ses algılama modeli kurulu değilse indirir (eski kurulumlar için); indirdiyse `true`.
#[tauri::command]
pub async fn ensure_vad(app: AppHandle) -> Result<bool, String> {
    fetch(&models::VAD, app).await
}

async fn fetch(m: &'static models::Model, app: AppHandle) -> Result<bool, String> {
    if model_path(m).is_file() {
        return Ok(false);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let url = m.url();
        let mut last = u64::MAX;
        download(&m.item(&url), &model_path(m), &mut |d, t| {
            let pct = t.map(|t| d * 100 / t.max(1)).unwrap_or(0);
            if pct != last {
                last = pct;
                let _ = app.emit("model-progress", json!({"id": m.id, "percent": pct}));
            }
        })
        .map(|_| true)
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Ayardaki, yoksa kurulu olanların en iyisi.
fn pick_model(s: &Settings) -> Option<&'static models::Model> {
    s.model
        .as_deref()
        .and_then(models::find)
        .filter(|m| model_path(m).is_file())
        .or_else(|| {
            models::WHISPER
                .iter()
                .rev()
                .find(|m| model_path(m).is_file())
        })
}

/// Açık sesli oturum: düşürülünce mikrofon kapanır.
pub struct Session {
    stop: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Mikrofondan bu süre boyunca hiç parça gelmezse aygıt kayıp sayılır (cpal sessizlikte de sürekli örnek verir).
const MIC_STALL: Duration = Duration::from_secs(3);
/// Yeniden bağlanma denemeleri arasındaki bekleme (sn): Sağlıklı → Toparlanıyor → Kayıp.
const MIC_RETRY_SECS: [u64; 3] = [1, 2, 4];

/// Son parçadan beri `MIC_STALL` geçtiyse mikrofon takılmış ya da gitmiştir.
fn mic_stalled(last_chunk: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_chunk) >= MIC_STALL
}

/// Mikrofonu yeniden açar (artan bekleme); `stop` gelirse ya da hepsi başarısız olursa `None`.
fn reopen_mic(
    mic: Option<&str>,
    stop: &AtomicBool,
) -> Option<(vyra_audio::Listener, mpsc::Receiver<Vec<f32>>)> {
    for secs in MIC_RETRY_SECS {
        std::thread::sleep(Duration::from_secs(secs));
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        if let Ok(pair) = vyra_audio::listen(mic) {
            return Some(pair);
        }
    }
    None
}

/// Aygıt kaybında: durumu "toparlanıyor" yapar, yeniden açmayı dener; olmazsa oturumu kapatıp kullanıcıya söyler.
fn recover_mic(
    app: &AppHandle,
    mic: Option<&str>,
    stop: &Arc<AtomicBool>,
    muted: &Arc<AtomicBool>,
) -> Option<(vyra_audio::Listener, mpsc::Receiver<Vec<f32>>)> {
    eprintln!("[vyra] mikrofon akışı kesildi; yeniden bağlanılıyor");
    emit_voice(app, true, muted.load(Ordering::SeqCst), "recovering");
    if let Some(pair) = reopen_mic(mic, stop) {
        eprintln!("[vyra] mikrofon yeniden bağlandı");
        emit_voice(app, true, muted.load(Ordering::SeqCst), "start");
        return Some(pair);
    }
    if !stop.load(Ordering::SeqCst) {
        eprintln!("[vyra] mikrofon yeniden bağlanamadı; sesli oturum kapatıldı");
        app.state::<App>().voice.lock_safe().take();
        emit_voice(app, false, false, "lost");
    }
    None
}

fn emit_voice(app: &AppHandle, on: bool, muted: bool, why: &str) {
    let _ = app.emit("voice-state", json!({"on": on, "muted": muted, "why": why}));
}

/// VAD iş parçacığından toplayıcıya giden olaylar.
enum Msg {
    Start,
    Dropped,
    Utter(Vec<f32>, Instant),
    /// Erken çeviri için soluklanmadaki ses (`VadEvent::Pause`).
    Pause(Vec<f32>),
    Resume,
}

type Heard = Result<Option<String>, String>;

/// Erken çeviri bundan yavaşsa (işlemcide büyük model) yapılmaz: boşa giden çeviri yeni sözü geciktirir.
const EARLY_MAX: Duration = Duration::from_millis(1200);

/// "Mikrofon hep açık"ta Vyra'ya konuşulduğu dönem: panel açıldı ya da az önce iş yapıldı. Bu sürede
/// isim gerekmez; dışında yalnız ayarlı uyanma sözüyle ("Hey Vyra" vb.) başlayan söz işlenir.
/// Süre kesin sınırdır; arka plan sesi/gürültüyle ASLA sonsuza uzatılmaz.
static ENGAGED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Takip penceresinde konuşmaya başlanmış tek bir cümlenin tamamlanması için azami süre (uzun cümle kesilmez).
const MAX_ENGAGED_UTTER: Duration = Duration::from_secs(45);

/// "Mikrofon hep açık" ve kullanıcı Vyra'ya dönmemiş: panel sese hiç tepki vermez (dalga, "Anlıyorum",
/// büyüme yok); odadaki ya da Discord'daki konuşma arayüzü oynatmasın. Ayar her karede okunmasın diye
/// 1 sn önbellekli.
fn quiet() -> bool {
    let mut c = QUIET_CACHE.lock_safe();
    let always = match *c {
        Some((t, v)) if t.elapsed() < Duration::from_secs(1) => v,
        _ => {
            let v = Settings::load().always_listen;
            *c = Some((Instant::now(), v));
            v
        }
    };
    always && !engaged()
}

pub fn engage_for(dur: Duration) {
    *ENGAGED.lock_safe() = Some(Instant::now() + dur);
}

/// Var olan daha uzun bir takip süresini kısaltmadan en az `dur` kadar uzatır.
pub fn engage_extend(dur: Duration) {
    let target = Instant::now() + dur;
    let mut g = ENGAGED.lock_safe();
    *g = Some(match *g {
        Some(cur) if cur > target => cur,
        _ => target,
    });
}

pub fn engage_notify(app: &AppHandle, dur: Duration) {
    if dur.is_zero() {
        disengage(app);
        return;
    }
    engage_for(dur);
    let _ = app.emit("followup-window", dur.as_millis() as u64);
}

pub fn disengage(app: &AppHandle) {
    *ENGAGED.lock_safe() = None;
    let _ = app.emit("followup-window", 0u64);
}

pub fn is_engaged() -> bool {
    engaged()
}

fn engaged() -> bool {
    ENGAGED.lock_safe().is_some_and(|t| Instant::now() < t)
}

/// Söz yalnız "Vyra, ..." ile başlıyorsa işlenmeli mi (nedeniyle). İki durum:
/// - "Mikrofon hep açık" ve kullanıcı son 20 sn'de Vyra'ya dönmedi (odadaki/aramadaki konuşma).
/// - Video/müzik çalıyor: hoparlörden gelen konuşma mikrofona girer ve gerçek insan sesi olduğu için
///   Silero onu ayıramaz (yankı iptali yok). Bu sırada medya komutları ("durdur", "sesi kıs") ve
///   iş sürerken "dur/hayır" isimsiz de geçer: video çalarken en çok bunlar söylenir.
fn need_name(text: &str, was_engaged: bool) -> Option<&'static str> {
    // Kullanıcı az önce Vyra ile konuşuyordu (uyanma sözü / Ctrl+Space / takip penceresi):
    // konuşma başladığında süre vardıysa (söz sürerken süre dolsa bile) takip komutunu yutma.
    if was_engaged || engaged() {
        return None;
    }
    if Settings::load().always_listen {
        return Some("mikrofon hep açık, isimle seslenilmedi");
    }
    // "dur/hayır" yalnız iş sürerken geçer: boştayken videodaki "No, ..." yeni istek olurdu.
    if vyra_core::media::intent(text).is_some()
        || (crate::interrupt(text).is_some() && crate::is_busy_now())
    {
        return None;
    }
    vyra_core::media::playing()
        .then_some("medya çalıyor, isimle seslenilmedi (hoparlör sesi olabilir)")
}

#[derive(Debug, PartialEq, Eq)]
enum Addressed {
    /// Yalnız "Hey Vyra" dendi (komut yok): dinlemeyi açıp asıl komutu bekle.
    WakeOnly,
    /// Kesinlikle Vyra'ya seslenildi ("Hey Vyra ...", "Vyra, ...", "... Vyra?").
    Command(String),
    /// İsim cümlenin ortasında "hey"siz geçti ("İşte Vyra onu görüp...": üçüncü tekil sohbet olabilir).
    Possible(String),
}

/// Etkin uyanma sözünü ayar dosyasından okur (varsayılan `"Hey Vyra"`).
fn current_wake() -> String {
    Settings::load().wake_word().to_string()
}

/// Söz kullanıcının ayarlı uyanma ifadesiyle mi söylendi (varsayılan YALNIZ `"Hey Vyra"`).
/// - Çok kelimeli ifadelerde (örn. varsayılan `"Hey Vyra"`, `"Hey Cano"`) tüm ifade birlikte aranır;
///   yalnız `"Vyra"` tek başına tetiklemez.
/// - Tek kelimeli özel ifadelerde (örn. `"Cano"`, `"Jarvis"`) o kelime (ve varsa önündeki `"Hey"`) eşleşir.
/// - İfade öncesi sohbet atılır; yalnız uyanma sözü dendiyse `WakeOnly` döner.
fn addressed(text: &str) -> Option<Addressed> {
    addressed_with(text, &current_wake())
}

fn addressed_with(text: &str, wake: &str) -> Option<Addressed> {
    const NAMES: &[&str] = &["vyra", "vira", "vera", "veyra"];
    const HEY: &[&str] = &["hey", "hei", "hi", "ey", "hay", "hej", "key", "kay"];
    const NOT: &[&str] = &[
        "veda", "vida", "bira", "sira", "dira", "fira", "vize", "kira", "tura", "vura", "yara",
        "zira", "vere", "viral", "verir", "verdi", "veya", "veri", "very", "sera", "hera", "vara",
        "viran", "viraj", "virus", "vergi", "verem", "verim", "verme", "verin", "verip", "veren",
        "varan", "vary", "viya", "kura", "sura", "bura",
    ];
    let fold = vyra_core::launch::fold;
    let is_hey = |fw: &str| HEY.contains(&fw);
    let is_vyra = |fw: &str, loose: bool| -> bool {
        if loose && fw == "vr" {
            return true;
        }
        let min_len = if loose { 3 } else { 4 };
        if NOT.contains(&fw) {
            return false;
        }
        let chars: Vec<char> = fw.chars().collect();
        if chars.len() < min_len {
            return false;
        }
        (0..=2usize.min(chars.len().saturating_sub(min_len))).any(|cut| {
            let core: String = chars[..chars.len() - cut].iter().collect();
            let max_edits = if cut > 0 {
                usize::from(loose)
            } else if loose {
                2
            } else {
                1
            };
            !NOT.contains(&core.as_str())
                && core.chars().count() >= min_len
                && NAMES.iter().any(|n| edits(&core, n) <= max_edits)
        })
    };
    let match_custom = |fw: &str, target: &str, after_hey: bool, explicit_pos: bool| -> bool {
        if fw.is_empty() || target.is_empty() {
            return false;
        }
        if fw == target {
            return true;
        }
        let tlen = target.chars().count();
        let flen = fw.chars().count();
        // Türkçe/çekim eki ("Cano'm" → "canom", "Cano'ya" → "canoya", "Canocum"): kök tam eşleşmeli.
        if tlen >= 3 && fw.starts_with(target) && flen <= tlen + 3 {
            return true;
        }
        // Uzun kelimelerde veya "Hey ..." arkasında 1 harf Whisper yazım hatasına izin ver.
        if (tlen >= 6 || (after_hey && tlen >= 4))
            && flen.abs_diff(tlen) <= 1
            && edits(fw, target) <= 1
        {
            return true;
        }
        // 4–5 harfli tek kelimelik özel uyanma sözlerinde (örn. "Cano") Whisper fonetik yazım kaymalarını yakala:
        // "Can'a" (cana), "Kano", "Çano" (cano), "Jano", "Canu", "Ceno" → eşleşir;
        // "Pano", "Sana", "Bana", "Tane", "Canım", "Can" gibi alakasız kelimeler RED edilir!
        if tlen >= 4 && explicit_pos && flen == tlen && edits(fw, target) == 1 {
            const COMMON_NON_WAKE: &[&str] = &[
                "canim", "canin", "cani", "canli", "pano", "sana", "bana", "dana", "tane", "kane",
                "fani", "hani", "yani", "mani", "tani", "yano", "mano", "nano", "kamo", "camo",
                "kado", "sado", "bado", "vado", "kalo", "malo", "salo",
            ];
            if !COMMON_NON_WAKE.contains(&fw) && phonetic_close(fw, target) {
                return true;
            }
        }
        false
    };
    let match_token = |fw: &str, target: &str, after_hey: bool, explicit_pos: bool| -> bool {
        if target == "vyra" {
            is_vyra(fw, after_hey)
        } else {
            match_custom(fw, target, after_hey, explicit_pos)
        }
    };

    let wake_tokens: Vec<String> = wake
        .split_whitespace()
        .map(fold)
        .filter(|w| !w.is_empty())
        .collect();
    let wake_tokens = if wake_tokens.is_empty() {
        vec!["hey".to_string(), "vyra".to_string()]
    } else {
        wake_tokens
    };

    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let folded: Vec<String> = words.iter().map(|w| fold(w)).collect();

    // Eşleşen aralık: (start, end_inclusive, explicit_address)
    let mut hit: Option<(usize, usize, bool)> = None;
    if wake_tokens.len() >= 2 {
        let k = wake_tokens.len();
        let first_hey = is_hey(&wake_tokens[0]);
        // 1) Ardışık çok kelimeli eşleşme ("Hey Vyra", "Hey Cano", "Ok Jarvis"...)
        if words.len() >= k {
            for i in 0..=words.len() - k {
                let first_ok = if first_hey {
                    is_hey(&folded[i])
                } else {
                    match_token(&folded[i], &wake_tokens[0], false, i == 0)
                };
                if !first_ok {
                    continue;
                }
                let rest_ok = (1..k).all(|j| {
                    let after_hey = j == 1 && first_hey;
                    match_token(&folded[i + j], &wake_tokens[j], after_hey, true)
                });
                if rest_ok {
                    hit = Some((i, i + k - 1, true));
                    break;
                }
            }
        }
        // 2) 2 kelimelik ifadede bitişik yazım ("Heyvira", "Hayvyra", "Heycano")
        // Yalnız gerçek "hey/hei/hay" öneki ve sıkı eşleşme: "kaydına" gibi kelimeler asla "Hey Vyra" sayılmaz!
        if hit.is_none() && k == 2 {
            const JOINED_HEY: &[&str] = &["hey", "hei", "hay", "key"];
            let joined = format!("{}{}", wake_tokens[0], wake_tokens[1]);
            for (i, fw) in folded.iter().enumerate() {
                if *fw == joined {
                    hit = Some((i, i, true));
                    break;
                }
                if first_hey {
                    if let Some(rest) = JOINED_HEY
                        .iter()
                        .find_map(|h| fw.strip_prefix(h).filter(|r| r.chars().count() >= 3))
                    {
                        if match_token(rest, &wake_tokens[1], false, true) {
                            hit = Some((i, i, true));
                            break;
                        }
                    }
                }
            }
        }
    } else {
        // Tek kelimeli özel uyanma sözü (örn. "Cano", "Jarvis"): isteğe bağlı "Hey" ön eki de kabul.
        let target = &wake_tokens[0];
        for (i, fw) in folded.iter().enumerate() {
            let prev_hey = i > 0 && is_hey(&folded[i - 1]);
            let start = if prev_hey { i - 1 } else { i };
            let after_punct = start > 0 && words[start - 1].ends_with(['.', '?', '!', ',', ':']);
            let explicit_pos = start == 0 || prev_hey || after_punct || i == words.len() - 1;
            let direct = match_token(fw, target, prev_hey, explicit_pos);
            const JOINED_HEY: &[&str] = &["hey", "hei", "hay", "key"];
            let joined_hey = !direct
                && JOINED_HEY
                    .iter()
                    .find_map(|h| fw.strip_prefix(h).filter(|r| r.chars().count() >= 3))
                    .is_some_and(|rest| match_token(rest, target, false, true));
            if direct || joined_hey {
                let explicit = explicit_pos || joined_hey;
                hit = Some((start, i, explicit));
                break;
            }
            // Whisper tek kelimeli özel adı iki parçaya böldüyse ("Can o" / "Ca no" → "cano"):
            if i + 1 < folded.len()
                && !fw.is_empty()
                && !folded[i + 1].is_empty()
                && folded[i + 1].chars().count() <= 2
            {
                let pair = format!("{fw}{}", folded[i + 1]);
                let pair_explicit =
                    start == 0 || prev_hey || after_punct || (i + 1) == words.len() - 1;
                if pair_explicit && pair == *target {
                    hit = Some((start, i + 1, true));
                    break;
                }
            }
        }
        // Boşluksuz dillerde (Japonca/Çince vb.) önek eşleşmesi
        if hit.is_none() && words.len() == 1 && !text.is_ascii() {
            let f_all = fold(text);
            if let Some(rest) = f_all.strip_prefix(target.as_str()) {
                return if rest.chars().count() >= 2 {
                    let trimmed = text.trim_start();
                    let cut_chars = wake.trim().chars().count();
                    let after: String = trimmed
                        .chars()
                        .skip(cut_chars)
                        .collect::<String>()
                        .trim_start_matches(|c: char| {
                            c.is_whitespace()
                                || matches!(c, ',' | '.' | '!' | '?' | '-' | ':' | '、' | '。')
                        })
                        .to_string();
                    if after.chars().filter(|c| c.is_alphanumeric()).count() >= 2 {
                        Some(Addressed::Command(after))
                    } else {
                        Some(Addressed::WakeOnly)
                    }
                } else {
                    Some(Addressed::WakeOnly)
                };
            }
        }
    }

    let (start, end, explicit) = hit?;
    let clean = |slice: &[&str]| -> String {
        slice
            .join(" ")
            .trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | '.' | '!' | '?' | '-' | ':')
            })
            .trim_end_matches([',', ' '])
            .to_string()
    };
    let has_content = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count() >= 2;

    let after = clean(&words[end + 1..]);
    if has_content(&after) {
        return Some(if explicit {
            Addressed::Command(after)
        } else {
            Addressed::Possible(text.to_string())
        });
    }

    let mut before = clean(&words[..start]);
    if has_content(&before) {
        if end == words.len() - 1 {
            if let Some(p) = words[end]
                .chars()
                .last()
                .filter(|c| matches!(c, '.' | '?' | '!'))
            {
                if !before.ends_with(['.', '?', '!']) {
                    before.push(p);
                }
            }
        }
        return Some(Addressed::Command(before));
    }

    Some(Addressed::WakeOnly)
}

/// Aynı uzunluktaki ve 1 harf farklı iki kelimenin fonetik olarak yakın olup olmadığını denetler.
/// Whisper'ın sık yaptığı ses yakınlıklarını yakalar (ünlü kayması `o↔a/u/e`, ünsüz yakınlığı `c↔k/j/g`, `t↔d`, `p↔b`, `v↔w/f`),
/// ilgisiz ilk-harf değişimlerini ("pano" ≠ "cano", "sana" ≠ "cano") reddeder.
fn phonetic_close(a: &str, b: &str) -> bool {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.len() != bc.len() {
        return false;
    }
    let is_vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let same_group = |x: char, y: char| -> bool {
        if x == y {
            return true;
        }
        if is_vowel(x) && is_vowel(y) {
            return true;
        }
        const GROUPS: &[&[char]] = &[
            &['c', 'k', 'j', 'g', 'q'],
            &['t', 'd'],
            &['p', 'b'],
            &['f', 'v', 'w'],
            &['s', 'z'],
            &['m', 'n'],
            &['l', 'r'],
        ];
        GROUPS.iter().any(|g| g.contains(&x) && g.contains(&y))
    };
    let mut diffs = 0usize;
    for (&x, &y) in ac.iter().zip(bc.iter()) {
        if x != y {
            if !same_group(x, y) {
                return false;
            }
            diffs += 1;
        }
    }
    diffs == 1
}

fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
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
    prev[b.len()]
}

/// Uzak ses eşiği: öğrenilen yakın konuşma seviyesinin bu oranının altı (~14 dB) atılır.
const NEAR: f32 = 0.2;

/// Kullanıcının yakın konuşma seviyesi. Yavaş unutur (kişi mikrofondan uzaklaşabilir, kazanç değişebilir).
#[derive(Default)]
struct Level(f32);

impl Level {
    fn near(&self, peak: f32) -> bool {
        peak >= self.0 * NEAR
    }
    fn learn(&mut self, peak: f32) {
        self.0 = (self.0 * 0.9).max(peak);
    }
}

/// Cümlenin en yüksek 20 ms'lik RMS seviyesi.
fn peak(pcm: &[f32]) -> f32 {
    pcm.chunks(320)
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .fold(0.0, f32::max)
}

/// Cümle bittikten sonra, devamı gelirse birleştirmek için ek bekleme. Whisper bu sürede zaten çalışır,
/// bu yüzden çoğu zaman ek gecikme yaratmaz: bekleme cümle sonundan sayılır, metnin hazır olmasından değil.
fn grace(parts: &[String]) -> Duration {
    grace_with(parts, &current_wake())
}

fn grace_with(parts: &[String], wake: &str) -> Duration {
    const OPEN: &[&str] = &[
        // Bağlaçlar / yarım kalan ifadeler
        "ve",
        "ama",
        "fakat",
        "sonra",
        "ardından",
        "ile",
        "için",
        "de",
        "da",
        "bir",
        "şunu",
        "bunu",
        "şuna",
        "buna",
        "and",
        "then",
        "but",
        "or",
        "the",
        "to",
        "a",
        // Fiilsiz nesne/tamlayan ile biten yarım cümleler ("Müziğin sesini..." + "biraz kıs")
        "sesini",
        "sesi",
        "müziği",
        "müziğin",
        "videoyu",
        "videonun",
        "şarkıyı",
        "şarkının",
        "ekranı",
        "pencereyi",
        "profilini",
        "sekmeyi",
        "spotify",
        "youtube",
        "discord",
    ];
    let raw = parts.join(" ");
    // İsim ("Hey Vyra." / "Cano.") kelimeleri uzunluk hesabını şişirmesin; yalnız isim dendiyse devamını bekle.
    let t = match addressed_with(&raw, wake) {
        Some(Addressed::WakeOnly) => return Duration::from_millis(1200),
        Some(Addressed::Command(c)) | Some(Addressed::Possible(c)) => c,
        None => raw,
    };
    let last = t
        .rsplit(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_lowercase();
    let closed = t.trim_end().ends_with(['.', '?', '!']) && !OPEN.contains(&last.as_str());
    let words = t.split_whitespace().count();
    // Kendi başına tam komut ("videoyu durdur", "Google'ı aç", "sesi kıs", "Discord'a geç", "bunu büyüt"): bağlaç/nesneyle bitmiyorsa hemen gider.
    let command = !OPEN.contains(&last.as_str())
        && (vyra_core::media::intent(&t).is_some()
            || (engaged() && vyra_core::media::followup_intent(&t).is_some())
            || vyra_core::desktop::intent(&t).is_some()
            || vyra_core::launch::open_intent(&t).is_some()
            || vyra_core::clock::answer(&t).is_some());
    Duration::from_millis(if command {
        200
    } else if closed && words >= 3 {
        450
    } else {
        1300
    })
}

/// Birleştirme kuralları (saf, test edilebilir): cümleler birikir, devamı gelirse bekleme iptal olur,
/// bekleme dolunca hepsi tek metin olarak çıkar.
#[derive(Default)]
struct Merge {
    parts: Vec<String>,
    deadline: Option<Instant>,
    speaking: bool,
}

impl Merge {
    fn start(&mut self) {
        self.speaking = true;
        self.deadline = None;
    }

    /// Cümle atıldı (kısa/gürültü) ya da metinsiz çıktı: bekleyen varsa bekleme sürer.
    fn nothing(&mut self, ended: Instant) {
        self.speaking = false;
        // Var olan bekleme korunur: gürültü bekleyen cümleyi geciktirmesin. Konuşma başlayıp atıldıysa (bekleme
        // iptal olmuştu) yeniden başlar.
        if !self.parts.is_empty() && self.deadline.is_none() {
            self.deadline = Some(ended + grace(&self.parts));
        }
    }

    fn text(&mut self, t: String, ended: Instant) {
        self.parts.push(t);
        self.speaking = false;
        self.deadline = Some(ended + grace(&self.parts));
    }

    fn due(&mut self, now: Instant) -> Option<String> {
        match self.deadline {
            Some(d) if !self.speaking && now >= d => {
                self.deadline = None;
                Some(std::mem::take(&mut self.parts).join(" "))
            }
            _ => None,
        }
    }
}

fn load_model(
    cache: &Arc<std::sync::Mutex<crate::LoadedModel>>,
    model: &'static models::Model,
) -> Result<Arc<vyra_stt::Transcriber>, String> {
    let mut c = cache.lock_safe();
    if let Some((id, t)) = c.as_ref() {
        if *id == model.id {
            return Ok(t.clone());
        }
    }
    let t = Arc::new(vyra_stt::Transcriber::load(&model_path(model)).map_err(|e| e.to_string())?);
    *c = Some((model.id, t.clone()));
    Ok(t)
}

fn load_gate(
    cache: &Arc<std::sync::Mutex<Option<Arc<vyra_stt::SpeechGate>>>>,
) -> Option<Arc<vyra_stt::SpeechGate>> {
    let mut c = cache.lock_safe();
    if c.is_none() && model_path(&models::VAD).is_file() {
        match vyra_stt::SpeechGate::load(&model_path(&models::VAD)) {
            Ok(g) => *c = Some(Arc::new(g)),
            Err(e) => eprintln!("[vyra] ses algılama modeli yüklenemedi: {e}"),
        }
    }
    c.clone()
}

/// Bir cümleyi metne çevirir: önce Silero (insan sesi var mı, baş-son gürültüyü kırp), sonra Whisper
/// (kullanıcının ayarlı uyanma sözü ipucuyla), sonra uydurma süzgeci. `None` = söylenmiş bir şey yok.
fn hear(
    t: &vyra_stt::Transcriber,
    gate: Option<&vyra_stt::SpeechGate>,
    lang: Option<&str>,
    wake: &str,
    pcm: &[f32],
) -> Result<Option<String>, String> {
    let trimmed;
    let pcm = match gate.map(|g| g.speech(pcm)) {
        Some(Ok(Some(v))) => {
            trimmed = v;
            &trimmed[..]
        }
        Some(Ok(None)) => return Ok(None),
        Some(Err(e)) => {
            eprintln!("[vyra] {e}"); // kapı bozulduysa sesi kaybetme, doğrudan Whisper'a ver
            pcm
        }
        None => pcm,
    };
    let extra_vocab = vyra_core::machine::stt_vocab();
    let text = t
        .transcribe_with_context(pcm, lang, wake, &extra_vocab)
        .map_err(|e| e.to_string())?;
    Ok((!vyra_stt::is_hallucination_with_context(&text, lang, wake, &extra_vocab)).then_some(text))
}

fn pill(app: &AppHandle, state: &str, label: &str) {
    if !crate::is_busy(app) {
        let _ = app.emit("pill-state", json!({"state": state, "label": label}));
    }
}

/// Toplayıcı: cümleleri sırayla metne çevirir, devamı gelebilecek kısa bir süre bekler, sonra tek mesaj
/// olarak ajana verir. Ses algılama bunu beklemez (ayrı iş parçacığı), konuşma her an yakalanır.
fn assemble(
    app: AppHandle,
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    model: &'static models::Model,
    lang: Option<String>,
) {
    let st = app.state::<App>();
    // Model ilk cümleden önce yüklensin: ilk komut model yüklemesini beklemesin.
    let stt = load_model(&st.stt, model);
    let gate = load_gate(&st.gate);
    if gate.is_none() {
        eprintln!(
            "[vyra] ses algılama modeli yok: yalnız enerji kapısı ve Whisper süzgeci çalışıyor"
        );
    }
    let mut m = Merge::default();
    // Kullanıcının mikrofona yakın konuşma seviyesi (anlaşılan cümlelerden öğrenilir).
    let mut voice = Level::default();
    // Birleştirilen sözün başladığı durdurma kuşağı: arada Durdur'a basıldıysa söz atılır.
    let mut m_epoch = crate::epoch(&app);
    // Soluklanmada erken yazıya çevrilen ses: cümle orada biterse çeviri hazırdır (~300 ms kazanç).
    let mut early: Option<(Vec<f32>, Heard)> = None;
    let mut last_cost = Duration::ZERO;
    // Konuşma başladığı anda devam penceresi açıktı: o tek cümle bitene dek (en çok 45 sn) korunur —
    // kullanıcı uzun cümle söylerken süre doldu diye sözü yarıda atılmaz ve panel kapanmaz!
    // Gürültü/sessizlik/uzak ses geldiğinde (m.parts boşsa) anında None yapılır; arka plan sesi süreyi uzatmaz.
    let mut engaged_turn_at: Option<Instant> = None;
    // Söylerken ön-yürütme ("Skydive söylerken başla", 0 jeton): cümlenin başındaki güvenli yerel
    // eylem (uygulama açma/odaklama, medya durdurma) konuşma sürerken anında yapılırsa buraya kaydedilir.
    let mut pre_done: Option<(String, String)> = None;
    while !stop.load(Ordering::SeqCst) {
        let msg = match rx.try_recv() {
            Ok(x) => x,
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                // Kuyruk boş: bekleme bittiyse birleştirilmiş metni gönder.
                if let Some(text) = m.due(Instant::now()) {
                    let did_pre = pre_done.take();
                    let was_engaged = engaged()
                        || engaged_turn_at
                            .take()
                            .is_some_and(|t0| t0.elapsed() <= MAX_ENGAGED_UTTER);
                    engaged_turn_at = None;
                    if crate::epoch(&app) != m_epoch {
                        continue; // Durdur'dan önce söylenmişti
                    }
                    let (text, uncertain) = if let Some(why) = need_name(&text, was_engaged) {
                        match addressed(&text) {
                            Some(Addressed::Command(t)) => {
                                // İş sürerken hemen ardına eklenen "şarkıyı geç" gibi sözler yutulmasın.
                                engage_extend(Duration::from_secs(20));
                                (t, false)
                            }
                            Some(Addressed::Possible(t)) => (t, true),
                            Some(Addressed::WakeOnly) => {
                                // Yalnız "Hey Vyra" dendi: paneli dinlemeye uyandır, asıl komutu bekle.
                                engage_notify(&app, Duration::from_secs(15));
                                let _ = app.emit("voice-wake", 15_000u64);
                                if std::env::var_os("VYRA_LOG").is_some() {
                                    eprintln!(
                                        "[vyra] uyanma sözü alındı, komut bekleniyor: {text:?}"
                                    );
                                }
                                continue;
                            }
                            None => {
                                if std::env::var_os("VYRA_LOG").is_some() {
                                    eprintln!("[vyra] {why}, atlandı: {text:?}");
                                }
                                let hint = if why.starts_with("medya") && engaged() {
                                    format!("Video çalarken \"{}, ...\" diye başla", current_wake())
                                } else {
                                    String::new()
                                };
                                pill(&app, "idle", &hint);
                                continue;
                            }
                        }
                    } else {
                        match addressed(&text) {
                            Some(Addressed::Command(t)) => {
                                engage_extend(Duration::from_secs(20));
                                (t, false)
                            }
                            Some(Addressed::Possible(t)) => (t, true),
                            Some(Addressed::WakeOnly) => {
                                engage_notify(&app, Duration::from_secs(15));
                                let _ = app.emit("voice-wake", 15_000u64);
                                continue;
                            }
                            // Devam penceresinde isim söylenmedi: Discord sohbeti olabilir, ajan `__IGNORE__` ile eleyebilir.
                            None => (text, Settings::load().always_listen),
                        }
                    };
                    // Anlamsız noktalama/tek harf asla ajana gitmesin ("." hatası).
                    if text.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
                        pill(&app, "idle", "");
                        continue;
                    }
                    // Devam penceresinde isim söylenmeden gelen anlamsız tek heceli gürültü/dolgu ("Daz", "Hım", "Güzel olmuş"):
                    // ajana hiç gönderme, paneli zıplatma, süreyi uzatma.
                    if uncertain && crate::is_uncertain_noise(&text) {
                        if std::env::var_os("VYRA_LOG").is_some() {
                            eprintln!("[vyra] devam penceresinde gürültü/yorum atlandı: {text:?}");
                        }
                        let _ = app.emit("pill-ignore", ());
                        continue;
                    }
                    #[cfg(debug_assertions)]
                    eprintln!("[vyra] duyulan (belirsiz={uncertain}): {text:?}");
                    let _ = app.emit("heard", json!({"text": text}));
                    let st = app.state::<App>();
                    // Söylerken ön-yürütme bu cümlenin tamamını zaten bitirdiyse ajanı hiç çağırma (0 jeton!).
                    if let Some((ref pre_cmd, ref pre_reply)) = did_pre {
                        let same_only = vyra_core::desktop::extract_safe_prefix(&text).is_some_and(
                            |(cmd, done)| {
                                done && vyra_core::launch::fold(&cmd)
                                    == vyra_core::launch::fold(pre_cmd)
                            },
                        );
                        if same_only {
                            vyra_core::history::add(&text, pre_reply, "local");
                            let _ = app.emit("history-changed", ());
                            st.push_note(format!("\"{text}\" → {pre_reply}"));
                            engage_notify(
                                &app,
                                Duration::from_secs(Settings::load().followup_secs as u64),
                            );
                            let _ = app
                                .emit("pill-state", json!({"state": "idle", "label": pre_reply}));
                            continue;
                        }
                        st.push_note(format!("already done while user was speaking: {pre_reply}"));
                    }
                    if let Err(e) = tauri::async_runtime::block_on(crate::dispatch_voice(
                        text,
                        uncertain,
                        app.clone(),
                        st.inner(),
                    )) {
                        let _ = app.emit("pill-state", json!({"state": "error", "label": e}));
                    }
                    continue;
                }
                let wait = m
                    .deadline
                    .map(|d| d.saturating_duration_since(Instant::now()))
                    .unwrap_or(Duration::from_millis(250))
                    .max(Duration::from_millis(5));
                match rx.recv_timeout(wait) {
                    Ok(x) => x,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        };
        match msg {
            Msg::Resume => early = None,
            Msg::Pause(pcm) => {
                let (Ok(t), true) = (&stt, last_cost < EARLY_MAX) else {
                    continue;
                };
                if !voice.near(peak(&pcm)) {
                    continue;
                }
                let t0 = Instant::now();
                let wake = current_wake();
                let r = hear(t, gate.as_deref(), lang.as_deref(), &wake, &pcm);
                last_cost = t0.elapsed();
                early = Some((pcm, r));
            }
            Msg::Start => {
                early = None;
                let fresh = m.parts.is_empty();
                m.start(); // devam ediyor: bekleyen metin yeni cümleyle birleşecek
                           // Süre ASLA uzatılmaz; yalnız cümle başlarken süre hâlâ açıksa bu tek cümle bitene dek korunur.
                if fresh {
                    engaged_turn_at = engaged().then(Instant::now);
                }
                if !quiet() || engaged_turn_at.is_some() {
                    let _ = app.emit("speech", true);
                }
            }
            Msg::Dropped => {
                m.nothing(Instant::now());
                if m.parts.is_empty() {
                    engaged_turn_at = None;
                }
                if !quiet() || engaged_turn_at.is_some() {
                    let _ = app.emit("speech", false);
                }
            }
            Msg::Utter(pcm, ended) => {
                let in_turn = engaged_turn_at.is_some();
                if !quiet() || in_turn {
                    let _ = app.emit("speech", false);
                }
                let e0 = crate::epoch(&app);
                if m.parts.is_empty() {
                    m_epoch = e0;
                    pre_done = None;
                } else if m_epoch != e0 {
                    m = Merge::default(); // durdurulmuş sözün devamı sayılmaz
                    m_epoch = e0;
                    engaged_turn_at = None;
                    pre_done = None;
                }
                let loud = peak(&pcm);
                if !voice.near(loud) {
                    m.nothing(ended); // uzaktan gelen ses (ezan, TV, yan oda): yazıya çevrilmez
                    if m.parts.is_empty() {
                        engaged_turn_at = None;
                    }
                    if std::env::var_os("VYRA_LOG").is_some() {
                        eprintln!("[vyra] uzak ses atıldı: {loud:.4} < {:.4}", voice.0 * NEAR);
                    }
                    continue;
                }
                // "Mikrofon hep açık"ta isimle seslenilmeden önce panel tepki vermez; ancak aktif devam cümlesi
                // sürüyorsa panel yarıda kapanmasın!
                if !quiet() || engaged_turn_at.is_some() {
                    pill(&app, "working", "Anlıyorum");
                }
                let t0 = Instant::now();
                let cached = early.take().filter(|(p, _)| *p == pcm).map(|(_, r)| r);
                let was_early = cached.is_some();
                let heard = match (cached, &stt) {
                    (Some(r), _) => r,
                    (None, Ok(t)) => {
                        let wake = current_wake();
                        let r = hear(t, gate.as_deref(), lang.as_deref(), &wake, &pcm);
                        last_cost = t0.elapsed();
                        r
                    }
                    (None, Err(e)) => Err(e.clone()),
                };
                if std::env::var_os("VYRA_LOG").is_some() {
                    let how = if was_early {
                        "erken çeviri hazırdı"
                    } else {
                        "çevrildi"
                    };
                    eprintln!(
                        "[vyra] {:.1}s ses → {} ms ({how}): {heard:?}",
                        pcm.len() as f32 / 16000.0,
                        t0.elapsed().as_millis()
                    );
                }
                if crate::epoch(&app) != e0 {
                    m = Merge::default(); // yazıya çevrilirken Durdur'a basıldı: at
                    engaged_turn_at = None;
                    pre_done = None;
                    continue;
                }
                match heard {
                    Ok(Some(t)) => {
                        voice.learn(loud);
                        m.text(t, ended);
                        let joined = m.parts.join(" ");
                        if !quiet() || engaged_turn_at.is_some() {
                            let _ = app.emit("heard-partial", json!({"text": joined}));
                        }
                        // Söylerken başla (0 jeton): cümlenin ilk kısmı güvenli, geri alınabilir bir yerel
                        // eylemse (uygulama/site açma, pencere odaklama, medya durdurma) kullanıcı konuşmasını
                        // bitirmeyi beklemeden HEMEN arka planda yürüt!
                        if pre_done.is_none() && !crate::is_busy(&app) {
                            let active_addr = engaged() || engaged_turn_at.is_some();
                            let cmd_body = match addressed(&joined) {
                                Some(Addressed::Command(c)) => Some(c),
                                None if active_addr => Some(joined.clone()),
                                _ => None,
                            };
                            if let Some(body) = cmd_body {
                                if let Some((safe_cmd, _)) =
                                    vyra_core::desktop::extract_safe_prefix(&body)
                                {
                                    if let Some(reply) =
                                        vyra_core::desktop::run_safe_prefix(&safe_cmd)
                                    {
                                        if std::env::var_os("VYRA_LOG").is_some() {
                                            eprintln!("[vyra] söylerken ön-yürütüldü (0 jeton): {safe_cmd:?} → {reply:?}");
                                        }
                                        pill(&app, "working", &reply);
                                        pre_done = Some((safe_cmd, reply));
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        m.nothing(ended);
                        if m.parts.is_empty() {
                            engaged_turn_at = None;
                            let _ = app.emit("pill-ignore", ());
                        }
                    }
                    Err(e) => {
                        m.nothing(ended);
                        if m.parts.is_empty() {
                            engaged_turn_at = None;
                        }
                        let _ = app.emit("pill-state", json!({"state": "error", "label": e}));
                    }
                }
            }
        }
    }
}

/// Ayara göre mikrofon akışını açar; `echo_cancel` açıksa (ve özel mikrofon seçili değilse)
/// PipeWire WebRTC AEC sanal kaynağını dener, hata olursa sessizce normal mikrofona düşer.
fn open_mic_stream(
    settings: &Settings,
) -> Result<(vyra_audio::Listener, mpsc::Receiver<Vec<f32>>), String> {
    if settings.echo_cancel && settings.mic.is_none() && crate::aec::is_available() {
        match crate::aec::enable() {
            Ok(src) => {
                // Doğrudan cpal aygıt listesinde görünüyorsa adıyla aç; değilse PIPEWIRE_NODE/PULSE_SOURCE
                // üzerinden yalnızca akış açılışı boyunca yönlendir ve hemen geri al.
                if let Some(dev) = vyra_audio::input_devices()
                    .into_iter()
                    .find(|d| d.eq_ignore_ascii_case(src) || d.contains("VyraAEC"))
                {
                    if let Ok(pair) = vyra_audio::listen(Some(&dev)) {
                        return Ok(pair);
                    }
                }
                let prev_pw = std::env::var_os("PIPEWIRE_NODE");
                let prev_pa = std::env::var_os("PULSE_SOURCE");
                std::env::set_var("PIPEWIRE_NODE", src);
                std::env::set_var("PULSE_SOURCE", src);
                let res = vyra_audio::listen(None);
                match prev_pw {
                    Some(v) => std::env::set_var("PIPEWIRE_NODE", v),
                    None => std::env::remove_var("PIPEWIRE_NODE"),
                }
                match prev_pa {
                    Some(v) => std::env::set_var("PULSE_SOURCE", v),
                    None => std::env::remove_var("PULSE_SOURCE"),
                }
                if let Ok(pair) = res {
                    return Ok(pair);
                }
            }
            Err(e) => {
                eprintln!("[vyra] yankı iptali başlatılamadı, normal mikrofona dönülüyor: {e}")
            }
        }
    } else if !settings.echo_cancel {
        crate::aec::disable();
    }
    vyra_audio::listen(settings.mic.as_deref()).map_err(|e| e.to_string())
}

/// Sesli oturumu açar: mikrofon açık kalır, her cümle bitince metne çevrilip ajana gider.
#[tauri::command]
pub fn voice_start(st: State<'_, App>, app: AppHandle) -> Result<(), String> {
    if st.voice.lock_safe().is_some() {
        return Ok(());
    }
    let settings = Settings::load();
    let model =
        pick_model(&settings).ok_or("Ses modeli yüklü değil (ayarlar: ses modeli indir)")?;
    let (listener, rx) = open_mic_stream(&settings)?;
    let (stop, muted) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let lang = settings
        .lang
        .clone()
        .filter(|l| !l.is_empty() && l != "auto");
    let (tx, mrx) = mpsc::channel::<Msg>();
    {
        let (a, s2, l2) = (app.clone(), stop.clone(), lang.clone());
        std::thread::spawn(move || assemble(a, mrx, s2, model, l2));
    }
    let (a, s2, m2) = (app.clone(), stop.clone(), muted.clone());
    let mic = settings.mic.clone();
    std::thread::spawn(move || {
        // Dinleyici bu iş parçacığına aittir: aygıt kaybolursa burada yeniden açılır.
        let (mut listener, mut rx) = (listener, rx);
        let mut vad = Vad::new();
        let (mut tick, mut last_active, mut was_muted) = (0u32, Instant::now(), false);
        let mut last_chunk = Instant::now();
        while !s2.load(Ordering::SeqCst) {
            let chunk = match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(c) => {
                    last_chunk = Instant::now();
                    c
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if !listener.is_lost() && !mic_stalled(last_chunk, Instant::now()) {
                        continue;
                    }
                    match recover_mic(&a, mic.as_deref(), &s2, &m2) {
                        Some((l, r)) => {
                            (listener, rx) = (l, r);
                            vad = Vad::new();
                            last_chunk = Instant::now();
                            continue;
                        }
                        None => break,
                    }
                }
                Err(_) => match recover_mic(&a, mic.as_deref(), &s2, &m2) {
                    Some((l, r)) => {
                        (listener, rx) = (l, r);
                        vad = Vad::new();
                        last_chunk = Instant::now();
                        continue;
                    }
                    None => break,
                },
            };
            if m2.load(Ordering::SeqCst) {
                if !was_muted {
                    was_muted = true;
                    vad = Vad::new(); // susturulunca yarım kalan konuşma tamponunu sıfırla
                    let _ = tx.send(Msg::Dropped);
                }
                continue; // sessize alındı: ses işlenmez
            }
            was_muted = false;
            for ev in vad.push(&chunk) {
                match ev {
                    VadEvent::Level(l) => {
                        tick += 1;
                        if tick % 2 == 0 && !quiet() {
                            let _ = a.emit("mic-level", l);
                        }
                    }
                    VadEvent::SpeechStart => {
                        last_active = Instant::now();
                        let _ = tx.send(Msg::Start);
                    }
                    VadEvent::Dropped => {
                        let _ = tx.send(Msg::Dropped);
                    }
                    VadEvent::Pause(pcm) => {
                        let _ = tx.send(Msg::Pause(pcm));
                    }
                    VadEvent::Resume => {
                        let _ = tx.send(Msg::Resume);
                    }
                    VadEvent::Utterance(pcm) => {
                        last_active = Instant::now();
                        let _ = tx.send(Msg::Utter(pcm, Instant::now()));
                    }
                }
            }
            if last_active.elapsed() > IDLE_END
                && !crate::is_busy(&a)
                && !Settings::load().always_listen
            {
                // Sessiz kalan oturumu kapat; panel bunu gösterir.
                let st = a.state::<App>();
                st.voice.lock_safe().take();
                emit_voice(&a, false, false, "idle");
                break;
            }
        }
    });
    *st.voice.lock_safe() = Some(Session { stop, muted });
    emit_voice(&app, true, false, "start");
    Ok(())
}

/// Sesli oturumu kapatır (mikrofon kapanır, yarım kalan konuşma ve takip penceresi sıfırlanır).
#[tauri::command]
pub fn voice_stop(st: State<'_, App>, app: AppHandle) {
    st.epoch.fetch_add(1, Ordering::SeqCst);
    st.voice.lock_safe().take();
    crate::aec::disable();
    disengage(&app);
    emit_voice(&app, false, false, "stop");
}

/// Mikrofonu oturumu kapatmadan sessize alır / açar. Susturulunca yarım kalan konuşma atılır.
#[tauri::command]
pub fn voice_mute(on: bool, st: State<'_, App>, app: AppHandle) {
    if on {
        st.epoch.fetch_add(1, Ordering::SeqCst);
        disengage(&app);
    }
    if let Some(s) = st.voice.lock_safe().as_ref() {
        s.muted.store(on, Ordering::SeqCst);
        emit_voice(&app, true, on, "mute");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(s: &str) -> u128 {
        grace_with(&[s.to_string()], "Hey Vyra").as_millis()
    }

    #[test]
    fn tamam_cumle_kisa_acik_cumle_uzun_bekler() {
        assert_eq!(g("YouTube'u aç ve ikinci hesaba geç."), 450);
        assert_eq!(g("YouTube'u aç ve"), 1300, "bağlaçla bitti, devamı gelecek");
        assert_eq!(g("Şunu yap,"), 1300);
        assert_eq!(g("Aç."), 1300, "tek kelime: devamı olabilir");
        assert_eq!(g("Sonra da, ve."), 1300);
        assert_eq!(
            g("Hey Veyra. Müziğin sesini."),
            1300,
            "isim çıkarılınca yarım nesne, kesilmez"
        );
        assert_eq!(g("Hey Vyra."), 1200, "yalnız isim: devamı beklenir");
    }

    #[test]
    fn devam_gelirse_bekleme_iptal_olur_ve_metinler_birlesir() {
        let t0 = Instant::now();
        let mut m = Merge::default();
        m.start();
        m.text("YouTube'u aç ve".into(), t0);
        assert_eq!(
            m.due(t0 + Duration::from_millis(1200)),
            None,
            "bağlaçla bitti, 1,3 sn beklenir"
        );
        m.start(); // aralıkta yeniden konuşmaya başladı
        assert_eq!(
            m.due(t0 + Duration::from_secs(10)),
            None,
            "konuşurken asla gönderme"
        );
        m.text("ikinci hesaba geç.".into(), t0 + Duration::from_secs(3));
        assert_eq!(m.due(t0 + Duration::from_millis(3400)), None);
        assert_eq!(
            m.due(t0 + Duration::from_millis(3500)).as_deref(),
            Some("YouTube'u aç ve ikinci hesaba geç.")
        );
        assert_eq!(m.due(t0 + Duration::from_secs(60)), None, "bir kez gider");
    }

    #[test]
    fn tek_tamam_cumle_hizli_gider_ve_gurultu_bekleyeni_bozmaz() {
        let t0 = Instant::now();
        let mut m = Merge::default();
        m.text("Sağ üstteki düğmeye tıkla.".into(), t0);
        m.nothing(t0 + Duration::from_millis(300)); // araya tıkırtı girdi, atıldı
        assert_eq!(
            m.due(t0 + Duration::from_millis(800)).as_deref(),
            Some("Sağ üstteki düğmeye tıkla.")
        );
        let mut e = Merge::default();
        e.nothing(t0);
        assert_eq!(
            e.due(t0 + Duration::from_secs(9)),
            None,
            "boşken hiçbir şey gitmez"
        );
    }

    #[test]
    fn iki_parca_birlikte_degerlendirilir() {
        let p = vec![
            "YouTube'u aç.".to_string(),
            "Sonra hesabı değiştir.".to_string(),
        ];
        assert_eq!(grace(&p).as_millis(), 450);
        // Varsayılan "Hey Vyra": YALNIZ "Hey Vyra" (ve doğrudan Whisper ses yakınları) uyanır; tek başına "Vyra" uyanmaz.
        let cmd = |s: &str| addressed_with(s, "Hey Vyra");
        assert_eq!(
            cmd("Hey Vyra, Google'ı aç."),
            Some(Addressed::Command("Google'ı aç.".into()))
        );
        assert_eq!(
            cmd("Hey Vira videoyu durdur"),
            Some(Addressed::Command("videoyu durdur".into()))
        );
        assert_eq!(
            cmd("Hey Vera, Discord'u aç."),
            Some(Addressed::Command("Discord'u aç.".into()))
        );
        assert_eq!(
            cmd("Heyvira saat kaç"),
            Some(Addressed::Command("saat kaç".into()))
        );
        assert_eq!(
            cmd("Hey Veira, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into())),
            "kayıttan"
        );
        assert_eq!(
            cmd("Keyvera, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into())),
            "kayıttan"
        );
        assert_eq!(
            cmd("Hey Viyra Spotify'ı aç"),
            Some(Addressed::Command("Spotify'ı aç".into()))
        );
        assert_eq!(
            cmd("One of them Hey Veyra. Saat kaç?"),
            Some(Addressed::Command("Saat kaç?".into())),
            "isim öncesi sohbet atılır"
        );
        assert_eq!(
            cmd("Spotify'ı aç Hey Vyra"),
            Some(Addressed::Command("Spotify'ı aç".into()))
        );
        assert_eq!(
            cmd("Hey Vyra."),
            Some(Addressed::WakeOnly),
            "yalnız uyanma sözü ajana nokta olarak gitmez"
        );
        // Tek başına "Vyra" artık varsayılan kipte TETİKLEMEZ:
        assert_eq!(
            cmd("Vyra, Google'ı aç."),
            None,
            "Hey olmadan Vyra tetiklemez"
        );
        assert_eq!(
            cmd("İşte Vyra onu görüp diyebilir daha niye böyle yaptık."),
            None,
            "sohbetteki Vyra tetiklemez"
        );
        assert_eq!(
            cmd("Discord'da şu an gördüğün kullanıcıyı engeller misin Vyra?"),
            None
        );
        assert_eq!(cmd("Vyra'ya sor bakalım"), None);
        assert_eq!(cmd("Vyra?"), None);
        assert_eq!(cmd("Yazdığım şeyi tekrardan yazıp."), None);
        assert_eq!(cmd("Viranşehir'e gidiyoruz"), None);
        assert_eq!(cmd("Verandada oturuyoruz"), None);
        assert_eq!(cmd("Heyecanlıyım"), None);
        assert_eq!(cmd("Veda etmek zor."), None, "yaygın kelime");
        assert_eq!(
            cmd("Videoları falan buradan izleme getirsene veya şarkıları dinlemeyi."),
            None,
            "veya Vyra değil"
        );
        assert_eq!(
            cmd("Verileri bana verin, verme oraya."),
            None,
            "ver/veri/verin Vyra değil"
        );
        assert_eq!(cmd("Virüs bulaşmış olabilir."), None, "virüs Vyra değil");
        assert_eq!(cmd("Very nice bro."), None, "very Vyra değil");
        assert_eq!(cmd("Mere'ye nasıl söyleyeceğimi bırakayım."), None);
        assert_eq!(cmd("Bira içelim mi"), None);
        assert_eq!(cmd("Hey nasılsın"), None);
        assert_eq!(
            cmd("Video kaydına başlar mısın?"),
            None,
            "kaydına != Hey Vyra"
        );
        assert_eq!(
            cmd("Hey Herdr, OBS'i başlatıp video kaydına başlar mısın?"),
            None
        );
        assert_eq!(
            cmd("Heyvira, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into()))
        );

        // Özelleştirilmiş tek kelimeli uyanma sözü ("Cano") ve başka diller ("Hey Jarvis", "ヘイヴィラ"):
        let cano = |s: &str| addressed_with(s, "Cano");
        assert_eq!(
            cano("Cano, Spotify'dan şarkı aç."),
            Some(Addressed::Command("Spotify'dan şarkı aç.".into()))
        );
        assert_eq!(
            cano("Hey Cano, sesi kıs"),
            Some(Addressed::Command("sesi kıs".into()))
        );
        assert_eq!(
            cano("Şarkıyı geç Cano"),
            Some(Addressed::Command("Şarkıyı geç".into()))
        );
        assert_eq!(
            cano("Cano'm, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into()))
        );
        assert_eq!(cano("Cano."), Some(Addressed::WakeOnly));
        assert_eq!(
            cano("Can'a, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into())),
            "Whisper Can'a kayması"
        );
        assert_eq!(
            cano("Kano, Spotify aç"),
            Some(Addressed::Command("Spotify aç".into())),
            "Whisper Kano fonetik yakın"
        );
        assert_eq!(
            cano("Jano, sesi kıs"),
            Some(Addressed::Command("sesi kıs".into()))
        );
        assert_eq!(
            cano("Can o, saat kaç?"),
            Some(Addressed::Command("saat kaç?".into())),
            "Whisper ikiye böldü"
        );
        assert_eq!(cano("Canım sıkıldı bugün"), None, "canım != Cano");
        assert_eq!(cano("Can naber"), None, "can != Cano");
        assert_eq!(cano("Pano nerede"), None, "pano != Cano");
        assert_eq!(cano("Sana dedim ya"), None, "sana != Cano");
        assert_eq!(cano("Bana ver"), None, "bana != Cano");
        assert_eq!(
            cano("Hey Vyra, saat kaç?"),
            None,
            "özel söz varken eski Hey Vyra tetiklemez"
        );

        let jarvis = |s: &str| addressed_with(s, "Hey Jarvis");
        assert_eq!(
            jarvis("Hey Jarvis, open Spotify"),
            Some(Addressed::Command("open Spotify".into()))
        );
        assert_eq!(
            jarvis("Hey Carvis, pause music"),
            Some(Addressed::Command("pause music".into()))
        );
        assert_eq!(
            jarvis("Jarvis is cool"),
            None,
            "çok kelimeli özel ifadede Hey gerekir"
        );
        assert_eq!(
            addressed_with("ヘイヴィラ音楽をかけて", "ヘイヴィラ"),
            Some(Addressed::Command("音楽をかけて".into())),
            "boşluksuz dil desteği"
        );
        let mut l = Level::default();
        assert!(l.near(0.01), "öğrenmeden önce her ses kabul");
        l.learn(0.2);
        assert!(!l.near(0.02), "yakın sesin çok altı (uzak) atılır");
        assert!(l.near(0.08));
        assert_eq!(grace(&["Google'ı aç.".to_string()]).as_millis(), 200);
        assert_eq!(grace(&["Videoyu durdur".to_string()]).as_millis(), 200);
        assert_eq!(grace(&["Google'ı aç ve".to_string()]).as_millis(), 1300);
    }

    #[test]
    fn mikrofon_takilmasi_esikte_kayip_sayilir() {
        let t0 = Instant::now();
        assert!(!mic_stalled(t0, t0 + Duration::from_millis(2_900)));
        assert!(mic_stalled(t0, t0 + MIC_STALL));
        assert!(
            !mic_stalled(t0 + Duration::from_secs(1), t0),
            "saat geriye giderse güvenli taraf: kayıp değil"
        );
        assert_eq!(MIC_RETRY_SECS, [1, 2, 4], "artan bekleme düzeni");
    }
}
