//! Medya ve ses: "videoyu durdur", "müziğe devam", "sonraki şarkı", "sesi kıs", "videonun sesini %50 yap".
//! Odak nerede olursa olsun (Vyra paneli odaktayken bile) çalışır, çünkü tuşa basmaz, oynatıcıya sistemden söyler:
//! Linux'ta MPRIS (D-Bus), PipeWire `wpctl` (sistem sesi) ve `pactl` (uygulama/video başına ses),
//! Windows'ta sistem medya/ses tuşları, macOS'ta AppleScript.
use crate::LockExt;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    Pause,
    Play,
    Toggle,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    VolumeSet(u32),
    Mute,
    Unmute,
    Status,
}

impl Media {
    pub fn parse(s: &str, percent: Option<u32>) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "pause" => Self::Pause,
            "play" => Self::Play,
            "toggle" => Self::Toggle,
            "next" => Self::Next,
            "previous" => Self::Previous,
            "volume_up" => Self::VolumeUp,
            "volume_down" => Self::VolumeDown,
            "volume_set" | "set_volume" => {
                let p = percent?;
                if p > 100 {
                    return None;
                }
                Self::VolumeSet(p)
            }
            "mute" => Self::Mute,
            "unmute" => Self::Unmute,
            "status" | "get_volume" => Self::Status,
            _ => return None,
        })
    }
}

/// Hangi oynatıcı: "video/youtube" tarayıcıdaki, "müzik/şarkı/spotify" müzik uygulaması, "system" tüm bilgisayar sesi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Any,
    Video,
    Music,
    System,
}

#[cfg(all(unix, not(target_os = "macos")))]
const BROWSERS: &[&str] = &[
    "firefox",
    "chrom",
    "zen",
    "brave",
    "vivaldi",
    "opera",
    "edge",
    "plasma-browser-integration",
    "epiphany",
    "falkon",
];

#[cfg(all(unix, not(target_os = "macos")))]
fn is_browser(s: &str) -> bool {
    let l = s.to_lowercase();
    BROWSERS.iter().any(|b| l.contains(b))
}

/// "yüzde elli", "%50", "50'ye", "yüzde 35" → 0..=100.
fn extract_percent(text: &str) -> Option<u32> {
    // 1) Rakam: "%50", "50%", "yüzde 50", "50'ye", "50 yap"
    let mut digits = String::new();
    let mut nums = vec![];
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if !digits.is_empty() {
            if let Ok(n) = digits.parse::<u32>() {
                nums.push(n);
            }
            digits.clear();
        }
    }
    if !digits.is_empty() {
        if let Ok(n) = digits.parse::<u32>() {
            nums.push(n);
        }
    }
    if let Some(&n) = nums.first().filter(|&&n| n <= 100) {
        return Some(n);
    }
    // 2) Türkçe/İngilizce sözle sayı: "yüzde elli", "yüzde yirmi beş", "fifty percent"
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .map(crate::launch::fold)
        .filter(|w| !w.is_empty())
        .collect();
    let mut total = 0u32;
    let mut found = false;
    for w in &words {
        // Ekleri buda ("elliye" -> "elli", "yuzde" hariç)
        if matches!(w.as_str(), "yuzde" | "percent") {
            continue;
        }
        let val = match w.as_str() {
            "sifir" | "sifira" | "zero" => Some(0),
            "bir" | "bire" | "one" => Some(1),
            "iki" | "ikiye" | "two" => Some(2),
            "uc" | "uce" | "three" => Some(3),
            "dort" | "dorde" | "four" => Some(4),
            "bes" | "bese" | "five" => Some(5),
            "alti" | "altiya" | "six" => Some(6),
            "yedi" | "yediye" | "seven" => Some(7),
            "sekiz" | "sekize" | "eight" => Some(8),
            "dokuz" | "dokuza" | "nine" => Some(9),
            "on" | "ona" | "ten" => Some(10),
            "yirmi" | "yirmiye" | "twenty" => Some(20),
            "otuz" | "otuza" | "thirty" => Some(30),
            "kirk" | "kirka" | "forty" => Some(40),
            "elli" | "elliye" | "fifty" => Some(50),
            "altmis" | "altmisa" | "sixty" => Some(60),
            "yetmis" | "yetmise" | "seventy" => Some(70),
            "seksen" | "seksene" | "eighty" => Some(80),
            "doksan" | "doksana" | "ninety" => Some(90),
            "yuz" | "yuze" | "hundred" => Some(100),
            _ => None,
        };
        if let Some(v) = val {
            found = true;
            total += v;
        }
    }
    (found && total <= 100).then_some(total)
}

/// Sözden medya isteği. Yalnız kısa ve açık cümleler; başka iş içeren ya da belirsiz söz ajana gider.
pub fn intent(text: &str) -> Option<(Media, Target)> {
    let t = crate::launch::fold(text);
    let words = text.split_whitespace().count();
    if words == 0 || words > 7 {
        return None;
    }
    // Çoklu iş ("3. videoyu aç ve sesi %50 yap") ajana gider.
    let raw_words: Vec<String> = text.split_whitespace().map(crate::launch::fold).collect();
    if raw_words
        .iter()
        .any(|w| matches!(w.as_str(), "ve" | "sonra" | "and" | "then"))
    {
        return None;
    }
    let has = |xs: &[&str]| xs.iter().any(|x| t.contains(x));
    let video = has(&[
        "video", "youtube", "twitch", "netflix", "film", "dizi", "stream",
    ]);
    let music = has(&[
        "muzi",
        "sarki",
        "parca",
        "spotify",
        "music",
        "song",
        "podcast",
        "track",
        "musik",
        "lied",
        "musique",
        "chanson",
        "musica",
        "cancion",
        "музык",
        "песн",
    ]);
    let system = has(&[
        "sistem",
        "bilgisayar",
        "pc",
        "genel",
        "system",
        "computer",
        "desktop",
        "ordinateur",
        "ordenador",
    ]);
    let generic = has(&["medya", "media", "yayin", "audio", "ses"]);
    let target = if system {
        Target::System
    } else if video {
        Target::Video
    } else if music {
        Target::Music
    } else {
        Target::Any
    };

    let has_word = |xs: &[&str]| raw_words.iter().any(|w| xs.contains(&w.as_str()));
    let has_word_prefix = |xs: &[&str]| {
        raw_words
            .iter()
            .any(|w| xs.iter().any(|p| w.starts_with(p)))
    };
    let vol_cue = has_word_prefix(&[
        "sesi",
        "sesin",
        "volume",
        "sound",
        "lautstarke",
        "volumen",
        "громкост",
    ]) || has(&["le son", "du son"]);

    // Sayfa içi / uygulama içi oynatıcı hedefi ("TikTok'taki sesi aç", "Instagram'daki sesi kapat"):
    // MPRIS bu web içi oynatıcıların kendi susturma düğmesini açamaz; sistem sesini yanlış oynatmak yerine ajana bırak.
    let in_page_player = has_word_prefix(&[
        "tiktok",
        "instagram",
        "reels",
        "shorts",
        "twitter",
        "kick",
        "discord",
    ]) || has(&["tiktok"]);
    let locative_in_app = raw_words.iter().any(|w| {
        w.ends_with("taki")
            || w.ends_with("teki")
            || w.ends_with("daki")
            || w.ends_with("deki")
            || w == "icindeki"
    });
    if in_page_player && (locative_in_app || vol_cue) {
        return None;
    }

    // Kısayol sözcükler: "sesi fulle" / "max volume" → %100, "sesi yarıya indir" / "half volume" → %50.
    // "son" (Türkçe son şarkı) ve "tam" (tamamdır) alt dize olarak asla ses komutu sayılmaz.
    if vol_cue {
        let max_cue = has_word(&["fulle", "full", "maksimum", "maximum", "max", "sonuna"])
            || has(&["tam ses", "en yuksek", "son ses"]);
        if max_cue && !has_word_prefix(&["kapat", "mute"]) {
            return Some((Media::VolumeSet(100), target));
        }
        if has_word_prefix(&[
            "yariya", "yarisi", "yarim", "half", "halfte", "moitie", "mitad",
        ]) {
            return Some((Media::VolumeSet(50), target));
        }
    }

    // Yüzdeli ses ayarı: "sesi %50 yap", "set volume to 50%", "volume 30%".
    if (vol_cue
        && has_word_prefix(&[
            "yap", "getir", "ayarla", "cek", "set", "to", "yuzde", "percent", "prozent", "pourcent",
        ]))
        || (vol_cue && text.contains('%'))
    {
        if let Some(pct) = extract_percent(text) {
            return Some((Media::VolumeSet(pct), target));
        }
    }

    // Çok dilli ses düzeyi: kelime sınırında eşleşir!
    // Örn. "YouTube'daki sesi aç" boşluksuzda "daKISesi" olup "kis" sanılmaz.
    if vol_cue || has_word_prefix(&["leiser", "lauter", "stumm", "mute", "unmute"]) {
        let m = if has_word_prefix(&["unmute", "entstumm"]) {
            Media::Unmute
        } else if has_word_prefix(&["kapat", "sustur", "mute", "stumm", "silenciar", "couper"]) {
            Media::Mute
        } else if has_word_prefix(&[
            "kis", "kiz", "azalt", "dusur", "indir", "down", "lower", "quieter", "softer",
            "leiser", "baisser", "bajar", "тише",
        ]) {
            Media::VolumeDown
        } else if has_word_prefix(&[
            "yukselt",
            "artir",
            "ac",
            "up",
            "louder",
            "higher",
            "lauter",
            "monter",
            "subir",
            "громче",
        ]) {
            Media::VolumeUp
        } else {
            return None;
        };
        return Some((m, target));
    }
    if words > 5 {
        return None;
    }
    let negated = has(&[
        "gecme",
        "degistirme",
        "atlama",
        "durdurma",
        "dont",
        "nicht",
        "pas",
    ]);
    // Uygulama adina gecis ("spotify'a gec", "youtube'a gec") pencere degistirmedir, sarki atlama degil.
    let track_noun = has(&[
        "sarki", "parca", "muzi", "video", "song", "music", "track", "bolum", "episode", "lied",
        "chanson", "cancion", "песн",
    ]);
    // Tek basina acik parca yonlendirme ("sonrakine gec", "next track", "previous song").
    if !negated && has(&["oncekine", "bir onceki", "previoustrack", "previoussong"]) {
        return Some((Media::Previous, target));
    }
    if !negated
        && has(&[
            "sonrakine",
            "siradakine",
            "bir sonraki",
            "nexttrack",
            "nextsong",
            "skipsong",
        ])
    {
        return Some((Media::Next, target));
    }
    if !(video || music || generic) {
        return None;
    }
    let next_verb = !negated
        && (has(&[
            "sonraki",
            "siradaki",
            "next",
            "atla",
            "skip",
            "uberspringen",
            "suivant",
            "siguiente",
            "следующ",
        ]) || (track_noun
            && (has_word(&[
                "gec",
                "geci",
                "gecelim",
                "gecer",
                "degistir",
                "degistirelim",
                "diger",
                "obur",
            ]) || has(&[
                "degistir",
                "diger sarki",
                "obur sarki",
                "diger parca",
                "diger video",
            ]))));
    let prev_verb = !negated
        && (has(&[
            "onceki",
            "previous",
            "vorherig",
            "precedent",
            "anterior",
            "предыдущ",
        ]) || (track_noun && has(&["basa sar", "bastan cal", "geri al", "restart", "rewind"])));
    let m = if prev_verb {
        Media::Previous
    } else if next_verb {
        Media::Next
    } else if !negated
        && has(&[
            "durdur",
            "duraklat",
            "pause",
            "stop",
            "pausieren",
            "pausar",
            "пауз",
        ])
    {
        Media::Pause
    } else if has(&[
        "devam",
        "oynat",
        "resume",
        "play",
        "fortsetzen",
        "weiter",
        "reprendre",
        "reanudar",
        "продолж",
    ]) || (video && has(&["baslat", "start"]))
        || (!video && has(&["cal"]) && !t.contains("calistir"))
    {
        Media::Play
    } else {
        return None;
    };
    Some((m, target))
}

/// Devam penceresinde (aktif bir medya calarken) kisaltilmis medya komutlari:
/// "bunu gec", "bunu da gec", "bunda geci" (Whisper), "sunu gec", "bunu degistir", "durdur".
/// Yalniz `playing()` iken ve aktif Vyra konusmasinda cagrilmalidir (oda sohbeti icin degil).
pub fn followup_intent(text: &str) -> Option<(Media, Target)> {
    if let Some(hit) = intent(text) {
        return Some(hit);
    }
    let words: Vec<String> = text
        .split_whitespace()
        .map(crate::launch::fold)
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 4 {
        return None;
    }
    let t = words.join(" ");
    if t.contains("gecme") || t.contains("degistirme") || t.contains("durdurma") {
        return None;
    }
    let has = |xs: &[&str]| words.iter().any(|w| xs.contains(&w.as_str()));
    let pronoun = has(&["bunu", "bunda", "sunu", "sunda", "onu", "bu", "su"]);
    if pronoun && has(&["gec", "geci", "gecelim", "atla", "degistir"]) {
        return Some((Media::Next, Target::Any));
    }
    if words.len() <= 2 && has(&["durdur", "duraklat", "pause"]) && (words.len() == 1 || pronoun) {
        return Some((Media::Pause, Target::Any));
    }
    if t == "geri al" || t == "basa sar" {
        return Some((Media::Previous, Target::Any));
    }
    None
}

/// Kullanıcıya gösterilecek kısa yanıt.
pub fn done_text(m: Media) -> String {
    match m {
        Media::Pause => "Durdurdum.".into(),
        Media::Play => "Devam ediyor.".into(),
        Media::Toggle => "Tamam.".into(),
        Media::Next => "Sonrakine geçtim.".into(),
        Media::Previous => "Öncekine döndüm.".into(),
        Media::VolumeUp => "Sesi açtım.".into(),
        Media::VolumeDown => "Sesi kıstım.".into(),
        Media::VolumeSet(p) => format!("Sesi %{p} yaptım."),
        Media::Mute => "Sesi kapattım.".into(),
        Media::Unmute => "Sesi açtım.".into(),
        Media::Status => "Tamam.".into(),
    }
}

fn ok(cmd: &mut Command) -> Result<(), String> {
    let s = cmd.status().map_err(|e| e.to_string())?;
    s.success()
        .then_some(())
        .ok_or_else(|| format!("{cmd:?} başarısız"))
}

#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, Clone)]
pub struct AudioStream {
    pub id: u32,
    pub app: String,
    pub media: String,
    pub volume_pct: Option<u32>,
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn list_streams() -> Vec<AudioStream> {
    let Ok(out) = Command::new("pactl").args(["list", "sink-inputs"]).output() else {
        return vec![];
    };
    if !out.status.success() {
        return vec![];
    }
    parse_sink_inputs(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn parse_sink_inputs(raw: &str) -> Vec<AudioStream> {
    let mut out = vec![];
    let mut cur: Option<AudioStream> = None;
    for line in raw.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Sink Input #") {
            if let Some(s) = cur.take() {
                out.push(s);
            }
            if let Ok(id) = rest.trim().parse::<u32>() {
                cur = Some(AudioStream {
                    id,
                    app: String::new(),
                    media: String::new(),
                    volume_pct: None,
                });
            }
            continue;
        }
        let Some(s) = cur.as_mut() else { continue };
        if l.starts_with("Volume:") && s.volume_pct.is_none() {
            // "front-left: 65536 / 100% / 0,00 dB"
            if let Some(pct) = l
                .split('/')
                .nth(1)
                .and_then(|p| p.trim().strip_suffix('%'))
                .and_then(|p| p.trim().parse::<u32>().ok())
            {
                s.volume_pct = Some(pct);
            }
        } else if let Some(v) = l.strip_prefix("application.name = ") {
            s.app = v.trim_matches('"').to_string();
        } else if let Some(v) = l.strip_prefix("media.name = ") {
            s.media = v.trim_matches('"').to_string();
        }
    }
    if let Some(s) = cur {
        out.push(s);
    }
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn playing_players() -> Vec<String> {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return vec![];
    };
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
        return vec![];
    };
    dbus.list_names()
        .unwrap_or_default()
        .into_iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .filter(|n| {
            zbus::blocking::Proxy::new(
                &conn,
                n.clone(),
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            )
            .and_then(|p| p.get_property::<String>("PlaybackStatus"))
            .is_ok_and(|s| s == "Playing")
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn match_stream<'a>(
    streams: &'a [AudioStream],
    target: Target,
    app: Option<&str>,
) -> Vec<&'a AudioStream> {
    if let Some(q) = app.map(str::trim).filter(|s| !s.is_empty()) {
        let fq = crate::launch::fold(q);
        if matches!(fq.as_str(), "system" | "sistem" | "bilgisayar" | "pc") {
            return vec![];
        }
        let direct: Vec<_> = streams
            .iter()
            .filter(|s| {
                let fa = crate::launch::fold(&s.app);
                let fm = crate::launch::fold(&s.media);
                fa.contains(&fq) || fm.contains(&fq) || (!fa.is_empty() && fq.contains(&fa))
            })
            .collect();
        if !direct.is_empty() {
            return direct;
        }
        if matches!(fq.as_str(), "video" | "youtube" | "tarayici" | "browser") {
            return streams
                .iter()
                .filter(|s| is_browser(&s.app) || s.media.to_lowercase().contains("youtube"))
                .collect();
        }
        if matches!(fq.as_str(), "muzik" | "music" | "sarki") {
            return streams
                .iter()
                .filter(|s| {
                    let l = s.app.to_lowercase();
                    !is_browser(&s.app) && !l.contains("discord") && !l.contains("vyra")
                })
                .collect();
        }
    }
    match target {
        Target::System => vec![],
        Target::Video => streams
            .iter()
            .filter(|s| is_browser(&s.app) || s.media.to_lowercase().contains("youtube"))
            .collect(),
        Target::Music => streams
            .iter()
            .filter(|s| {
                let l = s.app.to_lowercase();
                !is_browser(&s.app) && !l.contains("discord") && !l.contains("vyra")
            })
            .collect(),
        Target::Any => {
            // Şu an aktif olarak çalan bir medya oynatıcı (Spotify, YouTube/Zen...) varsa
            // bilgisayarın tüm sesini (ve Discord'u) değil, doğrudan çalan uygulamanın sesini ayarla!
            let active = playing_players();
            let mut hits = vec![];
            for p in &active {
                let short = p
                    .trim_start_matches("org.mpris.MediaPlayer2.")
                    .to_lowercase();
                for s in streams {
                    let la = s.app.to_lowercase();
                    let lm = s.media.to_lowercase();
                    let m = if is_browser(&short) {
                        is_browser(&la) || lm.contains("youtube")
                    } else {
                        short.contains(&la)
                            || la.contains(short.split('.').next().unwrap_or(&short))
                    };
                    if m && !hits.iter().any(|x: &&AudioStream| x.id == s.id) {
                        hits.push(s);
                    }
                }
            }
            hits
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system_volume_text() -> String {
    Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            // "Volume: 0.90" veya "Volume: 0.90 [MUTED]"
            let muted = s.contains("MUTED");
            let pct = s
                .split_whitespace()
                .nth(1)
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| (v * 100.0).round() as u32);
            match (pct, muted) {
                (Some(p), true) => format!("Sistem sesi: %{p} (sessizde)"),
                (Some(p), false) => format!("Sistem sesi: %{p}"),
                _ => s,
            }
        })
        .unwrap_or_else(|| "Sistem sesi: bilinmiyor".into())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn run(m: Media, target: Target) -> Result<(), String> {
    run_with_app(m, target, None).map(|_| ())
}

/// Ajan ve yerel yol için: ayrıntılı sonuç metni döner (`Status`, uygulama sesi vb.).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn run_with_app(m: Media, target: Target, app: Option<&str>) -> Result<String, String> {
    const SINK: &str = "@DEFAULT_AUDIO_SINK@";
    if matches!(m, Media::Status) {
        let mut lines = vec![system_volume_text()];
        let streams = list_streams();
        if !streams.is_empty() {
            lines.push("Ses akışları:".into());
            for s in streams {
                let v = s
                    .volume_pct
                    .map(|p| format!("%{p}"))
                    .unwrap_or_else(|| "?".into());
                lines.push(format!("- #{} {} (\"{}\"): {}", s.id, s.app, s.media, v));
            }
        }
        let players = mpris_status();
        if !players.is_empty() {
            lines.push("Medya oynatıcılar:".into());
            lines.extend(players);
        }
        return Ok(lines.join("\n"));
    }

    // Uygulama / çalan medya özelinde ses kontrolü (Target::System veya app="system" değilse).
    let explicit_system = target == Target::System
        || app.is_some_and(|a| {
            matches!(
                crate::launch::fold(a).as_str(),
                "system" | "sistem" | "bilgisayar" | "pc"
            )
        });
    if matches!(
        m,
        Media::VolumeSet(_) | Media::VolumeUp | Media::VolumeDown | Media::Mute | Media::Unmute
    ) && !explicit_system
    {
        let streams = list_streams();
        let mut matched = match_stream(&streams, target, app);
        // Birden fazla tarayıcı ses akışı varsa ve kullanıcı odaktaki YouTube sekmesindeyse yalnız o sekmenin sesini ayarla.
        if matched.len() > 1 && matched.iter().all(|s| is_browser(&s.app)) {
            if let Some(f) = crate::focus::read() {
                if is_browser(&f.class) {
                    let focused: Vec<_> = matched
                        .iter()
                        .copied()
                        .filter(|s| titles_match(&f.caption, &s.media))
                        .collect();
                    if !focused.is_empty() {
                        matched = focused;
                    }
                }
            }
        }
        if !matched.is_empty() {
            for s in &matched {
                let id = s.id.to_string();
                match m {
                    Media::VolumeSet(p) => {
                        ok(Command::new("pactl").args([
                            "set-sink-input-volume",
                            &id,
                            &format!("{p}%"),
                        ]))?;
                        if p > 0 {
                            let _ =
                                ok(Command::new("pactl").args(["set-sink-input-mute", &id, "0"]));
                        }
                    }
                    Media::VolumeUp => {
                        let next = (s.volume_pct.unwrap_or(50) + 15).min(100);
                        ok(Command::new("pactl").args([
                            "set-sink-input-volume",
                            &id,
                            &format!("{next}%"),
                        ]))?;
                        let _ = ok(Command::new("pactl").args(["set-sink-input-mute", &id, "0"]));
                    }
                    Media::VolumeDown => {
                        let next = s.volume_pct.unwrap_or(50).saturating_sub(15);
                        ok(Command::new("pactl").args([
                            "set-sink-input-volume",
                            &id,
                            &format!("{next}%"),
                        ]))?;
                    }
                    Media::Mute => {
                        ok(Command::new("pactl").args(["set-sink-input-mute", &id, "1"]))?;
                    }
                    Media::Unmute => {
                        ok(Command::new("pactl").args(["set-sink-input-mute", &id, "0"]))?;
                    }
                    _ => {}
                }
            }
            let mut names: Vec<String> = Vec::new();
            for s in &matched {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(&s.app)) {
                    names.push(s.app.clone());
                }
            }
            return Ok(format!("{} ({})", done_text(m), names.join(", ")));
        }
        if app.is_some() {
            return Err(format!(
                "\"{}\" için aktif ses akışı bulunamadı (açık akışlar: {})",
                app.unwrap_or_default(),
                streams
                    .iter()
                    .map(|s| format!("{} ({})", s.app, s.media))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }

    match m {
        Media::VolumeUp => {
            ok(Command::new("wpctl").args(["set-volume", "-l", "1.0", SINK, "10%+"]))
                .and_then(|_| ok(Command::new("wpctl").args(["set-mute", SINK, "0"])))
                .map(|_| done_text(m))
        }
        Media::VolumeDown => {
            ok(Command::new("wpctl").args(["set-volume", SINK, "10%-"])).map(|_| done_text(m))
        }
        Media::VolumeSet(p) => {
            ok(Command::new("wpctl").args(["set-volume", "-l", "1.0", SINK, &format!("{p}%")]))?;
            if p > 0 {
                let _ = ok(Command::new("wpctl").args(["set-mute", SINK, "0"]));
            }
            Ok(done_text(m))
        }
        Media::Mute => {
            ok(Command::new("wpctl").args(["set-mute", SINK, "1"])).map(|_| done_text(m))
        }
        Media::Unmute => {
            ok(Command::new("wpctl").args(["set-mute", SINK, "0"])).map(|_| done_text(m))
        }
        _ => mpris(m, target, app),
    }
}

/// İki video/pencere başlığının aynı videoya işaret edip etmediğini sadeleştirerek denetler.
/// Örn. `"(1) 24 SAATTE OYUN YAPTIM?! - YouTube — Zen Browser"` ↔ `"24 SAATTE OYUN YAPTIM?!"` → true.
pub fn titles_match(a: &str, b: &str) -> bool {
    let clean = |s: &str| -> String {
        let mut t = s.trim();
        // "(1) " gibi YouTube bildirim sayacını at.
        if let Some(rest) = t.strip_prefix('(') {
            if let Some((num, after)) = rest.split_once(')') {
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    t = after.trim_start();
                }
            }
        }
        for suf in [
            "— Zen Browser",
            "— Mozilla Firefox",
            "- Google Chrome",
            "- Chromium",
            "- Brave",
            "- Microsoft Edge",
            "- Vivaldi",
            "- Opera",
            "- YouTube",
            "- Twitch",
            "- Vimeo",
            "- SoundCloud",
            "| Netflix",
            "| Spotify",
        ] {
            if let Some((head, _)) = t.rsplit_once(suf) {
                t = head.trim_end();
            }
        }
        crate::launch::fold(t)
    };
    let fa = clean(a);
    let fb = clean(b);
    if fa.len() < 3 || fb.len() < 3 {
        return false;
    }
    fa == fb || fa.contains(&fb) || fb.contains(&fa)
}

#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, Clone)]
struct MprisPlayer {
    bus: String,
    short: String,
    status: String,
    title: String,
    artist: String,
}

#[cfg(all(unix, not(target_os = "macos")))]
fn mpris_meta(p: &zbus::blocking::Proxy<'_>) -> (String, String) {
    use std::collections::HashMap;
    use zbus::zvariant::OwnedValue;
    let Ok(meta) = p.get_property::<HashMap<String, OwnedValue>>("Metadata") else {
        return (String::new(), String::new());
    };
    let title = meta
        .get("xesam:title")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default();
    let artist = meta
        .get("xesam:artist")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .and_then(|v| v.into_iter().next())
        .unwrap_or_default();
    (title, artist)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn list_mpris(conn: &zbus::blocking::Connection) -> Vec<MprisPlayer> {
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else {
        return vec![];
    };
    let mut out = vec![];
    for n in dbus.list_names().unwrap_or_default() {
        let bus = n.to_string();
        if !bus.starts_with("org.mpris.MediaPlayer2.") {
            continue;
        }
        let Ok(p) = zbus::blocking::Proxy::new(
            conn,
            bus.clone(),
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
        ) else {
            continue;
        };
        let status = p
            .get_property::<String>("PlaybackStatus")
            .unwrap_or_else(|_| "?".into());
        let (title, artist) = mpris_meta(&p);
        let short = bus
            .trim_start_matches("org.mpris.MediaPlayer2.")
            .to_string();
        out.push(MprisPlayer {
            bus,
            short,
            status,
            title,
            artist,
        });
    }
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn mpris_status() -> Vec<String> {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return vec![];
    };
    list_mpris(&conn)
        .into_iter()
        .map(|p| {
            if p.title.is_empty() {
                format!("- {}: {}", p.short, p.status)
            } else if p.artist.is_empty() {
                format!("- {}: {} — \"{}\"", p.short, p.status, p.title)
            } else {
                format!(
                    "- {}: {} — \"{}\" ({})",
                    p.short, p.status, p.title, p.artist
                )
            }
        })
        .collect()
}

/// Şu an bir oynatıcı (video, müzik) çalıyor mu.
pub fn playing() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Ok(conn) = zbus::blocking::Connection::session() else {
            return false;
        };
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
            return false;
        };
        let names = dbus.list_names().unwrap_or_default();
        names
            .iter()
            .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
            .any(|n| {
                zbus::blocking::Proxy::new(
                    &conn,
                    n.to_string(),
                    "/org/mpris/MediaPlayer2",
                    "org.mpris.MediaPlayer2.Player",
                )
                .and_then(|p| p.get_property::<String>("PlaybackStatus"))
                .is_ok_and(|s| s == "Playing")
            })
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    false
}

/// Çalanı durdurur; devam ettirirken en son durdurulanı seçer.
/// `app` verilirse oynatıcı adı ve `xesam:title` üzerinden gerçekten eşleştirir; tarayıcıda birden fazla
/// YouTube sekmesi açıkken odaktaki sekme ile MPRIS başlığı uyuşmuyorsa YANLIŞ sekmeyi tetiklemez!
#[cfg(all(unix, not(target_os = "macos")))]
fn mpris(m: Media, target: Target, app: Option<&str>) -> Result<String, String> {
    use std::sync::Mutex;
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
    let all = list_mpris(&conn);
    let mut players: Vec<MprisPlayer> = all
        .iter()
        .filter(|p| match target {
            Target::Any | Target::System => true,
            Target::Video => is_browser(&p.bus),
            Target::Music => !is_browser(&p.bus),
        })
        .cloned()
        .collect();

    let app_q = app.map(str::trim).filter(|s| !s.is_empty());
    if let Some(q) = app_q {
        let fq = crate::launch::fold(q);
        if !matches!(fq.as_str(), "system" | "sistem" | "bilgisayar" | "pc") {
            let generic_browser = matches!(
                fq.as_str(),
                "zen" | "firefox" | "chrome" | "youtube" | "video" | "tarayici" | "browser"
            );
            let generic_music = matches!(fq.as_str(), "muzik" | "music" | "sarki");
            let filtered: Vec<MprisPlayer> = all
                .iter()
                .filter(|p| {
                    let fs = crate::launch::fold(&p.short);
                    let ft = crate::launch::fold(&p.title);
                    let fa = crate::launch::fold(&p.artist);
                    if generic_browser {
                        is_browser(&p.bus)
                    } else if generic_music {
                        !is_browser(&p.bus)
                    } else {
                        fs.contains(&fq)
                            || ft.contains(&fq)
                            || fa.contains(&fq)
                            || titles_match(q, &p.title)
                    }
                })
                .cloned()
                .collect();
            if filtered.is_empty() {
                let avail: Vec<String> = all
                    .iter()
                    .map(|p| {
                        if p.title.is_empty() {
                            format!("{} ({})", p.short, p.status)
                        } else {
                            format!("{} [\"{}\", {}]", p.short, p.title, p.status)
                        }
                    })
                    .collect();
                return Err(format!(
                    "UYARI: \"{q}\" ile eşleşen MPRIS oynatıcı yok (mevcut MPRIS: {}). Tarayıcıda başka bir YouTube sekmesini oynatmak/durdurmak için o sekmede `key(\"k\")` kullan.",
                    avail.join(", ")
                ));
            }
            players = filtered;
        }
    }

    if players.is_empty() {
        return Err("uygun bir medya oynatıcı yok".into());
    }

    // ÇOKLU TARAYICI MEDYA SEKMESİ KORUMASI (YouTube, Twitch, Vimeo, Netflix, SoundCloud, Spotify Web vb.):
    // Kullanıcı tarayıcıda bir medya sekmesine bakarken (veya tarayıcıda ≥2 ses akışı varken) tarayıcı
    // MPRIS'i arka plandaki BAŞKA bir medyaya bağlıysa, MPRIS ile yanlış sekmeyi başlatıp/durdurma!
    let browser_streams = list_streams()
        .into_iter()
        .filter(|s| is_browser(&s.app))
        .count();
    let is_web_media_caption = |cap: &str| -> bool {
        let l = cap.to_lowercase();
        const SITES: &[&str] = &[
            "youtube",
            "twitch",
            "vimeo",
            "netflix",
            "kick",
            "soundcloud",
            "spotify",
            "disney+",
            "prime video",
            "bilibili",
            "dailymotion",
            "apple music",
            "deezer",
            "plex",
            "jellyfin",
            "crunchyroll",
        ];
        SITES.iter().any(|s| l.contains(s))
    };
    let check_browser_mismatch = |p: &MprisPlayer| -> Result<(), String> {
        if !is_browser(&p.bus)
            || p.title.is_empty()
            || !matches!(m, Media::Play | Media::Pause | Media::Toggle)
        {
            return Ok(());
        }
        // Ajan özellikle arka plandaki o başlığı hedeflediyse izin ver.
        if let Some(q) = app_q {
            let fq = crate::launch::fold(q);
            let generic = matches!(
                fq.as_str(),
                "zen"
                    | "firefox"
                    | "chrome"
                    | "chromium"
                    | "brave"
                    | "edge"
                    | "youtube"
                    | "video"
                    | "tarayici"
                    | "browser"
            );
            if !generic
                && (titles_match(q, &p.title) || crate::launch::fold(&p.title).contains(&fq))
            {
                return Ok(());
            }
        }
        if let Some(f) = crate::focus::read() {
            if is_browser(&f.class)
                && (is_web_media_caption(&f.caption) || browser_streams >= 2)
                && !titles_match(&f.caption, &p.title)
            {
                return Err(format!(
                    "MISMATCH: Focused browser tab is \"{}\", but browser MPRIS is bound to background media \"{}\"! To play/pause the focused tab use key(\"k\") or key(\"Space\")/click; to control the background media pass app=\"{}\".",
                    f.caption, p.title, p.title
                ));
            }
        }
        Ok(())
    };

    let call = |p: &MprisPlayer, method: &str| -> Result<(), String> {
        zbus::blocking::Proxy::new(
            &conn,
            p.bus.clone(),
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
        )
        .map_err(|e| e.to_string())?
        .call_method(method, &())
        .map(|_| ())
        .map_err(|e| e.to_string())
    };
    let fmt_done = |p: &MprisPlayer| -> String {
        if p.title.is_empty() {
            done_text(m)
        } else {
            format!("{} ({})", done_text(m), p.title)
        }
    };

    let playing: Vec<&MprisPlayer> = players.iter().filter(|p| p.status == "Playing").collect();
    match m {
        Media::Pause => {
            if playing.is_empty() {
                for p in &players {
                    check_browser_mismatch(p)?;
                }
                for p in &players {
                    let _ = call(p, "Pause");
                }
                return Ok(players
                    .first()
                    .map(fmt_done)
                    .unwrap_or_else(|| done_text(m)));
            }
            for p in &playing {
                check_browser_mismatch(p)?;
            }
            for p in &playing {
                call(p, "Pause")?;
            }
            *LAST.lock_safe() = playing.first().map(|p| p.bus.clone());
            Ok(playing
                .first()
                .map(|p| fmt_done(p))
                .unwrap_or_else(|| done_text(m)))
        }
        Media::Play => {
            let last = LAST.lock_safe().clone();
            let chosen = last
                .as_deref()
                .and_then(|l| players.iter().find(|p| p.bus == l))
                .or_else(|| players.iter().find(|p| p.status == "Paused"))
                .or_else(|| players.first())
                .ok_or("devam ettirilecek oynatıcı yok")?;
            check_browser_mismatch(chosen)?;
            call(chosen, "Play")?;
            Ok(fmt_done(chosen))
        }
        _ => {
            let chosen = playing
                .first()
                .copied()
                .or_else(|| players.first())
                .ok_or("uygun bir medya oynatıcı yok")?;
            check_browser_mismatch(chosen)?;
            call(
                chosen,
                match m {
                    Media::Next => "Next",
                    Media::Previous => "Previous",
                    _ => "PlayPause",
                },
            )?;
            Ok(fmt_done(chosen))
        }
    }
}

#[cfg(windows)]
pub fn run(m: Media, _target: Target) -> Result<(), String> {
    let (vk, n) = match m {
        Media::Next => (176, 1),
        Media::Previous => (177, 1),
        Media::Pause | Media::Play | Media::Toggle => (179, 1),
        Media::Mute | Media::Unmute => (173, 1),
        Media::VolumeDown => (174, 5),
        Media::VolumeUp => (175, 5),
        Media::VolumeSet(_) | Media::Status => {
            return Err("Windows'ta yüzdeli ses ayarı henüz yok".into())
        }
    };
    let ps = format!("$w = New-Object -ComObject WScript.Shell; 1..{n} | ForEach-Object {{ $w.SendKeys([char]{vk}) }}");
    ok(Command::new("powershell").args(["-NoProfile", "-Command", &ps]))
}

#[cfg(windows)]
pub fn run_with_app(m: Media, target: Target, _app: Option<&str>) -> Result<String, String> {
    run(m, target).map(|_| done_text(m))
}

#[cfg(target_os = "macos")]
pub fn run(m: Media, _target: Target) -> Result<(), String> {
    let player = |cmd: &str| {
        format!(
            "repeat with a in {{\"Spotify\", \"Music\"}}\n if application a is running then tell application a to {cmd}\nend repeat"
        )
    };
    let script = match m {
        Media::VolumeUp => "set volume output volume ((output volume of (get volume settings)) + 10) without output muted".into(),
        Media::VolumeDown => "set volume output volume ((output volume of (get volume settings)) - 10)".into(),
        Media::VolumeSet(p) => format!("set volume output volume {p} without output muted"),
        Media::Mute => "set volume with output muted".into(),
        Media::Unmute => "set volume without output muted".into(),
        Media::Pause => player("pause"),
        Media::Play => player("play"),
        Media::Toggle => player("playpause"),
        Media::Next => player("next track"),
        Media::Previous => player("previous track"),
        Media::Status => return Err("macOS durum sorgusu henüz yok".into()),
    };
    ok(Command::new("osascript").args(["-e", &script]))
}

#[cfg(target_os = "macos")]
pub fn run_with_app(m: Media, target: Target, _app: Option<&str>) -> Result<String, String> {
    run(m, target).map(|_| done_text(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medya_niyeti() {
        let m = |t: &str| intent(t).map(|x| x.0);
        assert_eq!(
            intent("videoyu durdur"),
            Some((Media::Pause, Target::Video))
        );
        assert_eq!(
            m("Sesi biraz kız."),
            Some(Media::VolumeDown),
            "Whisper eş sesi"
        );
        assert_eq!(m("Videoyu duraklat"), Some(Media::Pause));
        assert_eq!(intent("müziği durdur"), Some((Media::Pause, Target::Music)));
        assert_eq!(m("şarkıyı devam ettir"), Some(Media::Play));
        assert_eq!(m("videoya devam et"), Some(Media::Play));
        assert_eq!(m("videoyu başlat"), Some(Media::Play));
        assert!(titles_match(
            "(1) 24 SAATTE OYUN YAPTIM?! - YouTube — Zen Browser",
            "24 SAATTE OYUN YAPTIM?!"
        ));
        assert!(!titles_match(
            "(1) 24 SAATTE OYUN YAPTIM?! - YouTube — Zen Browser",
            "Eray, Yapay Zekaya 200 Dolar Veriyor"
        ));
        assert_eq!(m("müzik çal"), Some(Media::Play));
        assert_eq!(m("sonraki şarkı"), Some(Media::Next));
        assert_eq!(m("sonraki şarkıya geç"), Some(Media::Next));
        assert_eq!(m("bu şarkıyı geç"), Some(Media::Next));
        assert_eq!(m("Bir şarkı geç."), Some(Media::Next));
        assert_eq!(m("şarkıyı değiştir"), Some(Media::Next));
        assert_eq!(m("sıradaki şarkı"), Some(Media::Next));
        assert_eq!(m("diğer şarkıya geç"), Some(Media::Next));
        assert_eq!(m("sonrakine geç"), Some(Media::Next));
        assert_eq!(m("öncekine dön"), Some(Media::Previous));
        assert_eq!(m("önceki şarkıya geç"), Some(Media::Previous));
        assert_eq!(m("şarkıyı geçme"), None);
        assert_eq!(
            followup_intent("Bunu geç"),
            Some((Media::Next, Target::Any))
        );
        assert_eq!(
            followup_intent("Bunu da geç"),
            Some((Media::Next, Target::Any))
        );
        assert_eq!(
            followup_intent("Bunda geçi."),
            Some((Media::Next, Target::Any))
        );
        assert_eq!(
            followup_intent("Şunu değiştir"),
            Some((Media::Next, Target::Any))
        );
        assert_eq!(followup_intent("Durdur"), Some((Media::Pause, Target::Any)));
        assert_eq!(
            followup_intent("Sağdan geç"),
            None,
            "oyun/sohbet yönü medya değil"
        );
        assert_eq!(followup_intent("Bunu geçme"), None);
        assert_eq!(m("sesi kıs"), Some(Media::VolumeDown));
        assert_eq!(m("sesi aç"), Some(Media::VolumeUp));
        assert_eq!(m("volume down"), Some(Media::VolumeDown));
        assert_eq!(m("sesi yükselt"), Some(Media::VolumeUp));
        assert_eq!(m("sesi kapat"), Some(Media::Mute));
        assert_eq!(m("pause the video"), Some(Media::Pause));
        // Yüzdeli ses ayarı:
        assert_eq!(
            intent("sesi %50 yap"),
            Some((Media::VolumeSet(50), Target::Any))
        );
        assert_eq!(
            intent("videonun sesini yüzde elliye getir"),
            Some((Media::VolumeSet(50), Target::Video))
        );
        assert_eq!(
            intent("YouTube sesini %35 yap"),
            Some((Media::VolumeSet(35), Target::Video))
        );
        assert_eq!(
            intent("Spotify sesini yüzde 20'ye getir"),
            Some((Media::VolumeSet(20), Target::Music))
        );
        assert_eq!(
            intent("müziğin sesini biraz kıs"),
            Some((Media::VolumeDown, Target::Music))
        );
        assert_eq!(
            intent("müziğin sesini yükselt"),
            Some((Media::VolumeUp, Target::Music))
        );
        assert_eq!(
            intent("bilgisayarın sesini kıs"),
            Some((Media::VolumeDown, Target::System))
        );
        // Türkçe "-ki + sesi" birleşimi boşluksuzda "kises" olup asla VolumeDown sayılmamalı!
        assert_eq!(
            intent("YouTube'daki sesi aç"),
            Some((Media::VolumeUp, Target::Video))
        );
        assert_eq!(
            intent("Tik Tok'taki sesi açman lazım."),
            None,
            "sayfa içi TikTok sesi ajana gitmeli, asla sesi kısmamalı"
        );
        assert_eq!(intent("Instagram'daki sesi aç"), None);
        // medya değil: ajana (veya uygulama açmaya) gider
        for t in [
            "Discord'u aç",
            "youtube'u kapat",
            "spotify'ı kapat",
            "spotify'ı başlat",
            "youtube'a geç",
            "spotify'a geç",
            "youtube'da geri git",
            "dur",
            "YouTube'da kedi videosu aç ve ilkini oynat",
            "3. videoyu aç ve sesi %50'ye getir",
            "spotify'ı çalıştır",
            "Tamamdır, şimdi Son şarkımızı aç.",
            "Sesi 125 yap",
        ] {
            assert_eq!(intent(t), None, "{t}");
        }
        assert_eq!(Media::parse("volume_set", Some(125)), None);
        assert_eq!(
            Media::parse("volume_set", Some(25)),
            Some(Media::VolumeSet(25))
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn pactl_akislari_ayristirilir() {
        let sample = r#"Sink Input #134
	Volume: front-left: 65536 / 100% / 0,00 dB,   front-right: 65536 / 100% / 0,00 dB
		application.name = "Discord"
		media.name = "Discord playback"
Sink Input #508
	Volume: front-left: 32768 /  50% / -18,06 dB,   front-right: 32768 /  50% / -18,06 dB
		application.name = "Zen"
		media.name = "AI Startupları - YouTube"
"#;
        let s = parse_sink_inputs(sample);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].id, 508);
        assert_eq!(s[1].app, "Zen");
        assert_eq!(s[1].volume_pct, Some(50));
        assert_eq!(match_stream(&s, Target::Video, None).len(), 1);
        assert_eq!(match_stream(&s, Target::Video, None)[0].id, 508);
        assert_eq!(match_stream(&s, Target::Any, Some("youtube"))[0].id, 508);
    }
}
