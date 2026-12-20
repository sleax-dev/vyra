//! Masaüstü/pencere hızlı yolu (modele gitmeden ~10 ms):
//! - Pencere değiştirme ("Discord'a geç", "tekrardan Discord'a gelebilirsin", "Spotify'a dön")
//! - Aktif pencere büyüt/küçült ("bunu büyüt", "pencereyi küçült")
//! - Monitörler arası pencere taşıma ("bunu sağ ekrana taşı", "Discord'u sol ekrana al", "diğer ekrana taşı")
//! - Oturum hafızası sıfırlama ("yeni sohbet", "hafızayı sıfırla")
//!
//! Yalnız geri alınabilir ve açık tek adımlı istekleri yakalar; belirsiz veya çok adımlı sözler ajana gider.
use crate::{focus, launch::fold};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopIntent {
    ResetSession,
    FocusWindow(String),
    MaximizeActive,
    MinimizeActive,
    MoveWindow {
        target: Option<String>,
        /// `"sol"`, `"sağ"`, `"ana"`, `"other"` veya monitör adı.
        monitor: String,
    },
}

/// Kısa ve açık masaüstü/pencere isteğini ayrıştırır.
pub fn intent(text: &str) -> Option<DesktopIntent> {
    let raw_words: Vec<&str> = text.split_whitespace().collect();
    if raw_words.is_empty() || raw_words.len() > 7 {
        return None;
    }
    let words: Vec<String> = raw_words
        .iter()
        .map(|w| fold(w))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return None;
    }
    // Çoklu işler ajana gider.
    if words
        .iter()
        .any(|w| matches!(w.as_str(), "ve" | "sonra" | "and" | "then"))
    {
        return None;
    }
    let joined = words.join(" ");

    // 1) Oturum / hafıza sıfırlama (çok dilli)
    if matches!(
        joined.as_str(),
        "yeni sohbet"
            | "yeni oturum"
            | "yeni sohbet baslat"
            | "yeni oturum baslat"
            | "sohbeti sifirla"
            | "oturumu sifirla"
            | "hafizayi sifirla"
            | "hafizayi temizle"
            | "baglami temizle"
            | "baglami sifirla"
            | "new chat"
            | "new session"
            | "reset memory"
            | "reset session"
            | "clear memory"
            | "neuer chat"
            | "neue sitzung"
            | "nouvelle session"
            | "nuevo chat"
            | "nueva sesion"
            | "новый чат"
    ) {
        return Some(DesktopIntent::ResetSession);
    }

    // 2) Aktif pencere büyüt / küçült (çok dilli)
    if matches!(
        joined.as_str(),
        "bunu buyut"
            | "buyut tamamen"
            | "tamamen buyut"
            | "pencereyi buyut"
            | "bu pencereyi buyut"
            | "tam ekran yap"
            | "ekrani kapla"
            | "maximize"
            | "maximize window"
            | "maximize this"
            | "fenster maximieren"
            | "maximieren"
            | "maximiser"
            | "maximizar"
            | "развернуть окно"
    ) {
        return Some(DesktopIntent::MaximizeActive);
    }
    if matches!(
        joined.as_str(),
        "bunu kucult"
            | "pencereyi kucult"
            | "bu pencereyi kucult"
            | "simge durumuna kucult"
            | "alta al"
            | "pencereyi alta al"
            | "minimize"
            | "minimize window"
            | "minimize this"
            | "fenster minimieren"
            | "minimieren"
            | "minimiser"
            | "minimizar"
            | "свернуть окно"
    ) {
        return Some(DesktopIntent::MinimizeActive);
    }

    // 3) Pencereyi başka ekrana taşı ("bunu sol ekrana taşı", "Discord'u sağ ekrana al", "sol mönütörden sağ mönütöre al")
    if words.last().is_some_and(|w| {
        matches!(
            w.as_str(),
            "tasi" | "tasir" | "al" | "gonder" | "at" | "gecir" | "move"
        )
    }) || (words.first().is_some_and(|w| w == "move")
        && (joined.contains("monitor") || joined.contains("screen")))
    {
        let monitor = if joined.contains("sag ekran")
            || joined.contains("sag monitor")
            || joined.contains("sag monutor")
            || joined.contains("right monitor")
            || joined.contains("right screen")
        {
            Some("sağ".to_string())
        } else if joined.contains("sol ekran")
            || joined.contains("sol monitor")
            || joined.contains("sol monutor")
            || joined.contains("left monitor")
            || joined.contains("left screen")
        {
            Some("sol".to_string())
        } else if joined.contains("ana ekran")
            || joined.contains("birincil ekran")
            || joined.contains("primary monitor")
        {
            Some("ana".to_string())
        } else if joined.contains("diger ekran")
            || joined.contains("obur ekran")
            || joined.contains("diger monitor")
            || joined.contains("obur monitor")
            || joined.contains("diger monutor")
            || joined.contains("other monitor")
            || joined.contains("other screen")
        {
            Some("other".to_string())
        } else {
            None
        };
        if let Some(monitor) = monitor {
            // Baştaki hedef uygulama adını (varsa) çıkar: "Discord'u sağ ekrana taşı" → target = Some("discord")
            let target = extract_move_target(&raw_words);
            return Some(DesktopIntent::MoveWindow { target, monitor });
        }
    }

    // 4) Açık pencereye geçiş ("Discord'a geç", "Spotify'a dön", "tekrardan Discord'a gelebilirsin", "switch to Discord")
    if let Some(target) = extract_focus_target(&raw_words, &words) {
        return Some(DesktopIntent::FocusWindow(target));
    }

    None
}

fn strip_tr_case(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’');
    if let Some((head, _)) = trimmed.split_once(['\'', '’']) {
        return fold(head);
    }
    let f = fold(trimmed);
    for suf in ["ya", "ye", "yi", "yu", "a", "e", "i", "u"] {
        if let Some(stem) = f.strip_suffix(suf).filter(|s| s.chars().count() >= 3) {
            return stem.to_string();
        }
    }
    f
}

fn extract_move_target(raw_words: &[&str]) -> Option<String> {
    let first = fold(raw_words.first()?);
    if matches!(
        first.as_str(),
        "bunu" | "bu" | "pencereyi" | "ekrani" | "sol" | "sag" | "diger" | "obur" | "ana" | "move"
    ) {
        return None;
    }
    let t = strip_tr_case(raw_words[0]);
    (t.chars().count() >= 2).then_some(t)
}

fn extract_focus_target(raw_words: &[&str], words: &[String]) -> Option<String> {
    // İngilizce: "switch to Discord", "focus Spotify", "bring Discord to front", "bring up Discord"
    if words.len() >= 2 && words[0] == "focus" {
        return Some(words[1..].join(" "));
    }
    if words.len() >= 3 && words[0] == "switch" && words[1] == "to" {
        return Some(words[2..].join(" "));
    }
    if words.len() >= 3 && words[0] == "bring" && words[1] == "up" {
        return Some(words[2..].join(" "));
    }
    if words.len() >= 4
        && words[0] == "bring"
        && words[words.len() - 2] == "to"
        && words[words.len() - 1] == "front"
    {
        return Some(words[1..words.len() - 2].join(" "));
    }
    // Türkçe iki kelimeli odak fiilleri: "Discord'u önüme getir", "Zen'i öne getir", "tarayıcıyı ekrana getir"
    let verb_len = if words.len() >= 3
        && matches!(words[words.len() - 1].as_str(), "getir" | "getirir" | "al")
        && matches!(
            words[words.len() - 2].as_str(),
            "onume" | "one" | "ekrana" | "ekranima"
        ) {
        2
    } else if words.len() >= 2
        && matches!(
            words.last()?.as_str(),
            "gec"
                | "gecelim"
                | "gecebilirsin"
                | "don"
                | "donelim"
                | "donebilirsin"
                | "gel"
                | "gelebilirsin"
                | "odaklan"
        )
    {
        1
    } else {
        return None;
    };
    // Baştaki nezaket/dolgu kelimelerini atla
    let mut start = 0;
    while start + verb_len < words.len()
        && matches!(
            words[start].as_str(),
            "tamam" | "simdi" | "tekrar" | "tekrardan" | "geri" | "hadi" | "lutfen" | "bi" | "bir"
        )
    {
        start += 1;
    }
    let mid = &raw_words[start..raw_words.len() - verb_len];
    if mid.is_empty() || mid.len() > 2 {
        return None;
    }
    let raw_last_mid = fold(mid.last()?);
    let last_mid = strip_tr_case(mid.last()?);
    // Medya veya belirsiz zamirler pencere odağı değildir
    const SKIP: &[&str] = &[
        "sarki",
        "sarkiyi",
        "muzik",
        "muzigi",
        "parca",
        "parcayi",
        "video",
        "videoyu",
        "sonraki",
        "sonrakine",
        "onceki",
        "oncekine",
        "siradaki",
        "siradakine",
        "bunu",
        "sunu",
        "onu",
        "bun",
        "sun",
        "geri",
        "ileri",
        "bura",
        "buraya",
        "ora",
        "oraya",
        "sura",
        "suraya",
        "sag",
        "saga",
        "sol",
        "sola",
    ];
    if SKIP.contains(&raw_last_mid.as_str()) || SKIP.contains(&last_mid.as_str()) {
        return None;
    }
    let mut target = if mid.len() == 2 {
        format!("{} {last_mid}", fold(mid[0]))
    } else {
        last_mid
    };
    // Çok dilli yaygın tarayıcı takma adı → bu bilgisayarın gerçek varsayılan tarayıcısı
    if matches!(
        target.as_str(),
        "tarayici" | "browser" | "navigateur" | "navegador" | "браузер"
    ) {
        target = crate::machine::profile()
            .default_browser
            .unwrap_or_else(|| "browser".into());
    }
    (target.chars().count() >= 2).then_some(target)
}

/// Masaüstü isteğini yerelde KWin üzerinden uygular. Eşleşen pencere yoksa `None` döner (ajana düşsün).
pub fn run(intent: DesktopIntent) -> Option<String> {
    let wins = focus::read_windows();
    let active = wins
        .iter()
        .find(|w| w.active && !w.class.to_lowercase().contains("vyra"));
    match intent {
        DesktopIntent::ResetSession => None, // `vyra-app` tarafından yönetilir
        DesktopIntent::FocusWindow(target) => {
            let w = focus::find_window(&wins, &target)?;
            focus::activate_window(&w.id).ok()?;
            let name = w.class.rsplit('.').next().unwrap_or(&w.class);
            Some(format!("{name} öne getirildi."))
        }
        DesktopIntent::MaximizeActive => {
            let w = active?;
            focus::window_action(&w.id, "maximize", None).ok()?;
            Some("Pencere büyütüldü.".into())
        }
        DesktopIntent::MinimizeActive => {
            let w = active?;
            focus::window_action(&w.id, "minimize", None).ok()?;
            Some("Pencere küçültüldü.".into())
        }
        DesktopIntent::MoveWindow { target, monitor } => {
            let w = match target {
                Some(ref t) => focus::find_window(&wins, t)?,
                None => active?,
            };
            let dest = if monitor == "other" {
                // Diğer monitörü açık pencerelerin veya monitörlerin dışındaki çıktıdan seç;
                // basitçe mevcut ekran "DP-1" ise "sağ", değilse "sol" (veya farklı çıktı).
                let others: Vec<&str> = wins
                    .iter()
                    .map(|x| x.output.as_str())
                    .filter(|o| !o.is_empty() && *o != w.output)
                    .collect();
                if let Some(&o) = others.first() {
                    o.to_string()
                } else if w.output.ends_with('1') {
                    "sağ".to_string()
                } else {
                    "sol".to_string()
                }
            } else {
                monitor
            };
            focus::window_action(&w.id, "move", Some(&dest)).ok()?;
            Some("Pencere diğer ekrana taşındı.".into())
        }
    }
}

/// Söylerken ön-yürütme (Skydive "söylerken başla"): uzun bir cümlenin ilk güvenli, geri alınabilir
/// yerel parçasını (uygulama/site açma, pencere odaklama, medya durdurma/ses) ayıklar.
/// Dönen değer: `(yerel_komut, cumle_tamami_mi)`. Yıkıcı veya olumsuz ifadelerde kesinlikle `None` döner.
pub fn extract_safe_prefix(text: &str) -> Option<(String, bool)> {
    let raw = text.trim();
    if raw.len() < 4 {
        return None;
    }
    let low = raw.to_lowercase();
    // Olumsuzlama veya yıkıcı fiil varsa ön-yürütme ASLA tetiklenmez.
    const BLOCK: &[&str] = &[
        "açma",
        "acma",
        "kapat",
        "sil",
        "vazgeç",
        "vazgec",
        "iptal",
        "boşver",
        "bosver",
        "değil",
        "degil",
        "don't",
        "dont",
        "do not",
        "close",
        "delete",
        "cancel",
        "never",
        "nicht",
        "schließ",
        "ne ferme",
        "no cierres",
        "shutdown",
        "reboot",
    ];
    if BLOCK.iter().any(|b| low.contains(b)) {
        return None;
    }

    // 1) Türkçe bağ-fiil kalıpları ("OBS'i açıp ...", "YouTube'u açıp ...", "Discord'a geçip ...", "Videoyu durdurup ..."):
    let words: Vec<&str> = raw.split_whitespace().collect();
    for (idx, w) in words.iter().enumerate() {
        if idx == 0 || idx > 4 {
            continue;
        }
        let fw = fold(w);
        let mapped = match fw.as_str() {
            "acip" | "acipte" => Some("aç"),
            "gecip" => Some("geç"),
            "durdurup" | "duraklatip" => Some("durdur"),
            "kisip" => Some("kıs"),
            _ => None,
        };
        if let Some(verb) = mapped {
            let mut head = words[..idx].join(" ");
            head.push(' ');
            head.push_str(verb);
            let is_complete = idx + 1 >= words.len();
            if is_safe_local_cmd(&head) {
                return Some((head, is_complete));
            }
            return None;
        }
    }

    // 2) Noktalama veya bağlaçtan önceki ilk cümlecik ("Discord'u aç, Renata'ya gir", "Open Spotify and play..."):
    let mut split_at: Option<usize> = None;
    for sep in [",", ";", ".", "?", "!"] {
        if let Some(pos) = raw.find(sep) {
            if pos >= 4 && split_at.is_none_or(|p| pos < p) {
                split_at = Some(pos);
            }
        }
    }
    for kw in [
        " ve ",
        " sonra ",
        " ardından ",
        " bir de ",
        " and ",
        " then ",
        " und ",
        " dann ",
        " et ",
        " puis ",
        " y ",
        " luego ",
        " и ",
        " потом ",
    ] {
        if let Some(pos) = low.find(kw) {
            if pos >= 4 && split_at.is_none_or(|p| pos < p) {
                split_at = Some(pos);
            }
        }
    }
    let (candidate, is_complete) = match split_at {
        Some(pos) => {
            let head = raw[..pos].trim();
            let tail = raw[pos..].trim_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ';' | '.' | '?' | '!')
            });
            (head, tail.is_empty())
        }
        None => (raw, true),
    };
    is_safe_local_cmd(candidate).then(|| (candidate.to_string(), is_complete))
}

/// Komutun %100 güvenli, geri alınabilir, 0-jeton yerel bir ön-yürütme olup olmadığını denetler.
fn is_safe_local_cmd(cmd: &str) -> bool {
    // 1) Medya: yalnız durdurma veya ses ayarı (şarkı atlama / oynatma bağlam gerektirebilir, ön-yürütülmez).
    if let Some((m, _)) = crate::media::intent(cmd) {
        return matches!(
            m,
            crate::media::Media::Pause
                | crate::media::Media::VolumeDown
                | crate::media::Media::VolumeUp
                | crate::media::Media::VolumeSet(_)
                | crate::media::Media::Mute
        );
    }
    // 2) Masaüstü: odaklama / büyütme / küçültme / monitör taşıma (ResetSession hariç).
    if let Some(di) = intent(cmd) {
        return !matches!(di, DesktopIntent::ResetSession);
    }
    // 3) Uygulama/site açma: "youtube'da kedi videosu aç" gibi aramalı ifadeler hariç tekil uygulama/site.
    if let Some(target) = crate::launch::open_intent(cmd) {
        if let Some((_, rest)) = target.split_once(['\'', '’']) {
            if rest.contains(char::is_whitespace) {
                return false;
            }
        }
        return true;
    }
    false
}

/// Güvenli yerel ön-yürütme komutunu uygular (~10-40 ms, 0 LLM jetonu). Başarısızsa sessizce `None`.
pub fn run_safe_prefix(cmd: &str) -> Option<String> {
    if let Some((m, target)) = crate::media::intent(cmd) {
        if matches!(
            m,
            crate::media::Media::Pause
                | crate::media::Media::VolumeDown
                | crate::media::Media::VolumeUp
                | crate::media::Media::VolumeSet(_)
                | crate::media::Media::Mute
        ) {
            return crate::media::run_with_app(m, target, None).ok();
        }
    }
    if let Some(di) = intent(cmd) {
        if !matches!(di, DesktopIntent::ResetSession) {
            return run(di);
        }
    }
    crate::launch::quick(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masaustu_hizli_yol_niyeti() {
        assert_eq!(intent("Yeni sohbet"), Some(DesktopIntent::ResetSession));
        assert_eq!(
            intent("Hafızayı sıfırla"),
            Some(DesktopIntent::ResetSession)
        );
        assert_eq!(intent("reset memory"), Some(DesktopIntent::ResetSession));
        assert_eq!(intent("Bunu büyüt"), Some(DesktopIntent::MaximizeActive));
        assert_eq!(
            intent("Büyüt tamamen."),
            Some(DesktopIntent::MaximizeActive)
        );
        assert_eq!(
            intent("Sol mönütörden sağ mönütörü al."),
            Some(DesktopIntent::MoveWindow {
                target: None,
                monitor: "sağ".into()
            })
        );
        assert_eq!(
            intent("Pencereyi küçült"),
            Some(DesktopIntent::MinimizeActive)
        );
        assert_eq!(
            intent("Discord'a geç"),
            Some(DesktopIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            intent("Tamam tekrardan Discord'a gelebilirsin."),
            Some(DesktopIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            intent("Spotify'a dön"),
            Some(DesktopIntent::FocusWindow("spotify".into()))
        );
        assert_eq!(
            intent("switch to Discord"),
            Some(DesktopIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            intent("Bunu sol ekrana taşı"),
            Some(DesktopIntent::MoveWindow {
                target: None,
                monitor: "sol".into(),
            })
        );
        assert_eq!(
            intent("Discord'u sağ ekrana taşı"),
            Some(DesktopIntent::MoveWindow {
                target: Some("discord".into()),
                monitor: "sağ".into(),
            })
        );
        assert_eq!(
            intent("Diğer ekrana taşı"),
            Some(DesktopIntent::MoveWindow {
                target: None,
                monitor: "other".into(),
            })
        );
        // Medya ve çok adımlı komutlar buraya DÜŞMEMELİ:
        assert_eq!(intent("Bu şarkıyı geç"), None);
        assert_eq!(intent("Bunu geç"), None);
        assert_eq!(intent("Sonraki şarkıya geç"), None);
        assert_eq!(intent("Discord'a geç ve Ali'ye yaz"), None);

        // Söylerken ön-yürütme (Skydive "söylerken başla") testleri:
        assert_eq!(
            extract_safe_prefix("OBS'i açıp kaydı başlatır mısın?"),
            Some(("OBS'i aç".into(), false))
        );
        assert_eq!(
            extract_safe_prefix("Discord'u aç, Renata'nın profiline gir"),
            Some(("Discord'u aç".into(), false))
        );
        assert_eq!(
            extract_safe_prefix("Open Spotify and play my liked songs"),
            Some(("Open Spotify".into(), false))
        );
        assert_eq!(
            extract_safe_prefix("Videoyu durdur, Spotify'dan şarkı aç"),
            Some(("Videoyu durdur".into(), false))
        );
        assert_eq!(
            extract_safe_prefix("Discord'a geçip Renata'ya bak"),
            Some(("Discord'a geç".into(), false))
        );
        assert_eq!(
            intent("Discord'u önüme getir"),
            Some(DesktopIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            intent("bring Discord to front"),
            Some(DesktopIntent::FocusWindow("discord".into()))
        );
        assert_eq!(
            extract_safe_prefix(
                "Discord'u önüme getir, ondan sonra Renata kullanıcısının profilini aç."
            ),
            Some(("Discord'u önüme getir".into(), false))
        );
        assert_eq!(
            extract_safe_prefix("Discord'u aç."),
            Some(("Discord'u aç".into(), true))
        );
        // Olumsuz / yıkıcı / arama içerenler ASLA ön-yürütülmez:
        assert_eq!(extract_safe_prefix("Discord'u açma, sadece bak"), None);
        assert_eq!(extract_safe_prefix("OBS'i kapat ve yeniden aç"), None);
        assert_eq!(extract_safe_prefix("Bilgisayarı kapat"), None);
        assert_eq!(extract_safe_prefix("YouTube'da kedi videosu aç"), None);
    }
}
