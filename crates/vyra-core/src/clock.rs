//! "Saat kaç?", "bugün ayın kaçı?": modele gitmeden, yerel saatle anında yanıt.
use chrono::{Datelike, Local, NaiveDateTime, Timelike};

pub fn answer(text: &str) -> Option<String> {
    answer_at(text, Local::now().naive_local())
}

/// Ajan bağlam başlığı için yerel tarih ve saat (`YYYY-MM-DD HH:MM`).
pub fn now_stamp() -> String {
    let n = Local::now().naive_local();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        n.year(),
        n.month(),
        n.day(),
        n.hour(),
        n.minute()
    )
}

fn answer_at(text: &str, now: NaiveDateTime) -> Option<String> {
    // `fold` boşlukları da siler: kelime kelime katlanır.
    let t: String = text
        .split_whitespace()
        .map(crate::launch::fold)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let t = t.as_str();
    if t.split_whitespace().count() > 6
        || t.split_whitespace()
            .any(|w| ["ve", "sonra", "and", "then"].contains(&w))
    {
        return None;
    }
    let has = |xs: &[&str]| xs.iter().any(|x| t.contains(x));
    let hm = format!("{:02}:{:02}", now.hour(), now.minute());
    if has(&["saat kac", "saat ne", "sat kac"]) {
        return Some(format!("Saat {hm}."));
    }
    // Diğer dillerde saat: (sorunun parçası, yanıt kalıbı). Yanıt sorunun dilinde.
    const TIME: &[(&str, &str)] = &[
        ("what time", "It's {}."),
        ("wie spät", "Es ist {}."),
        ("wieviel uhr", "Es ist {}."),
        ("wie viel uhr", "Es ist {}."),
        ("qué hora", "Son las {}."),
        ("que hora", "Son las {}."),
        ("quelle heure", "Il est {}."),
        ("che ore", "Sono le {}."),
        ("que horas", "São {}."),
        ("hoe laat", "Het is {}."),
        ("która godzina", "Jest {}."),
        ("который час", "Сейчас {}."),
        ("сколько времени", "Сейчас {}."),
        ("котра година", "Зараз {}."),
        ("كم الساعة", "الساعة {}."),
        ("何時", "{}です。"),
        ("几点", "现在{}。"),
        ("幾點", "現在{}。"),
        ("몇 시", "지금 {}입니다."),
    ];
    // Türkçe dışı harfler (ä, é, ó) `fold`da korunmaz: özgün metnin küçük harflisiyle eşleşir.
    let low: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let low = low.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((_, f)) = TIME.iter().find(|(q, _)| low.contains(q)) {
        return Some(f.replace("{}", &hm));
    }
    if has(&[
        "ayin kaci",
        "tarih ne",
        "bugun ne",
        "hangi gun",
        "gunlerden ne",
        "bugunun tarihi",
        "what day",
        "whats the date",
    ]) {
        const AY: [&str; 12] = [
            "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül",
            "Ekim", "Kasım", "Aralık",
        ];
        const GUN: [&str; 7] = [
            "Pazartesi",
            "Salı",
            "Çarşamba",
            "Perşembe",
            "Cuma",
            "Cumartesi",
            "Pazar",
        ];
        return Some(format!(
            "{} {} {}, {}.",
            now.day(),
            AY[now.month0() as usize],
            now.year(),
            GUN[now.weekday().num_days_from_monday() as usize]
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saat_ve_tarih() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 17)
            .unwrap()
            .and_hms_opt(5, 7, 0)
            .unwrap();
        let a = |t: &str| answer_at(t, now);
        assert_eq!(a("Saat kaç?").as_deref(), Some("Saat 05:07."));
        assert_eq!(a("saat kaç oldu").as_deref(), Some("Saat 05:07."));
        assert_eq!(
            a("Bugün ayın kaçı?").as_deref(),
            Some("17 Aralık 2026, Perşembe.")
        );
        assert_eq!(
            a("Bugün günlerden ne?").as_deref(),
            Some("17 Aralık 2026, Perşembe.")
        );
        assert_eq!(
            a("Sat kaç?").as_deref(),
            Some("Saat 05:07."),
            "Whisper 'sat' yazsa da saat verir"
        );
        assert_eq!(a("Ne satıyor?"), None, "ilgisiz soru ajana gider");
        assert_eq!(a("What time is it?").as_deref(), Some("It's 05:07."));
        assert_eq!(a("Wie spät ist es?").as_deref(), Some("Es ist 05:07."));
        assert_eq!(a("¿Qué hora es?").as_deref(), Some("Son las 05:07."));
        assert_eq!(a("Который час?").as_deref(), Some("Сейчас 05:07."));
        assert_eq!(a("今何時ですか").as_deref(), Some("05:07です。"));
        assert_eq!(a("现在几点了").as_deref(), Some("现在05:07。"));
        assert_eq!(a("كم الساعة الآن؟").as_deref(), Some("الساعة 05:07."));
        assert_eq!(a("saat kaçta toplantım var ve hatırlat"), None);
        assert_eq!(
            a("Saat kaçta açılıyor Discord'daki etkinlik, bakar mısın"),
            None,
            "uzun soru ajana"
        );
    }
}
