//! Whisper'ın (large-v3 / turbo, base, small) tanıdığı bütün diller: kod, yerel ad, İngilizce ad, yazı sistemi.
//! Kaynak: whisper.cpp `g_lang` tablosu (100 dil). Yazı sistemi, gürültüden uydurulan başka alfabedeki
//! metni ayıklamak için kullanılır (`script_ok`).

pub struct Lang {
    pub code: &'static str,
    pub native: &'static str,
    pub english: &'static str,
    pub script: &'static str,
}

const fn l(
    code: &'static str,
    native: &'static str,
    english: &'static str,
    script: &'static str,
) -> Lang {
    Lang {
        code,
        native,
        english,
        script,
    }
}

pub const ALL: &[Lang] = &[
    l("tr", "Türkçe", "Turkish", "latin"),
    l("en", "English", "English", "latin"),
    l("de", "Deutsch", "German", "latin"),
    l("es", "Español", "Spanish", "latin"),
    l("fr", "Français", "French", "latin"),
    l("it", "Italiano", "Italian", "latin"),
    l("pt", "Português", "Portuguese", "latin"),
    l("ru", "Русский", "Russian", "cyrillic"),
    l("ar", "العربية", "Arabic", "arabic"),
    l("zh", "中文", "Chinese", "han"),
    l("yue", "粵語", "Cantonese", "han"),
    l("ja", "日本語", "Japanese", "japanese"),
    l("ko", "한국어", "Korean", "korean"),
    l("hi", "हिन्दी", "Hindi", "devanagari"),
    l("nl", "Nederlands", "Dutch", "latin"),
    l("pl", "Polski", "Polish", "latin"),
    l("uk", "Українська", "Ukrainian", "cyrillic"),
    l("fa", "فارسی", "Persian", "arabic"),
    l("az", "Azərbaycanca", "Azerbaijani", "latin"),
    l("ca", "Català", "Catalan", "latin"),
    l("sv", "Svenska", "Swedish", "latin"),
    l("id", "Bahasa Indonesia", "Indonesian", "latin"),
    l("fi", "Suomi", "Finnish", "latin"),
    l("vi", "Tiếng Việt", "Vietnamese", "latin"),
    l("he", "עברית", "Hebrew", "hebrew"),
    l("el", "Ελληνικά", "Greek", "greek"),
    l("ms", "Bahasa Melayu", "Malay", "latin"),
    l("cs", "Čeština", "Czech", "latin"),
    l("ro", "Română", "Romanian", "latin"),
    l("da", "Dansk", "Danish", "latin"),
    l("hu", "Magyar", "Hungarian", "latin"),
    l("ta", "தமிழ்", "Tamil", "tamil"),
    l("no", "Norsk", "Norwegian", "latin"),
    l("nn", "Nynorsk", "Nynorsk", "latin"),
    l("th", "ไทย", "Thai", "thai"),
    l("ur", "اردو", "Urdu", "arabic"),
    l("hr", "Hrvatski", "Croatian", "latin"),
    l("bg", "Български", "Bulgarian", "cyrillic"),
    l("lt", "Lietuvių", "Lithuanian", "latin"),
    l("la", "Latina", "Latin", "latin"),
    l("mi", "Māori", "Maori", "latin"),
    l("ml", "മലയാളം", "Malayalam", "malayalam"),
    l("cy", "Cymraeg", "Welsh", "latin"),
    l("sk", "Slovenčina", "Slovak", "latin"),
    l("te", "తెలుగు", "Telugu", "telugu"),
    l("lv", "Latviešu", "Latvian", "latin"),
    l("bn", "বাংলা", "Bengali", "bengali"),
    l("sr", "Српски / Srpski", "Serbian", "cyrillic"),
    l("sl", "Slovenščina", "Slovenian", "latin"),
    l("kn", "ಕನ್ನಡ", "Kannada", "kannada"),
    l("et", "Eesti", "Estonian", "latin"),
    l("mk", "Македонски", "Macedonian", "cyrillic"),
    l("br", "Brezhoneg", "Breton", "latin"),
    l("eu", "Euskara", "Basque", "latin"),
    l("is", "Íslenska", "Icelandic", "latin"),
    l("hy", "Հայերեն", "Armenian", "armenian"),
    l("ne", "नेपाली", "Nepali", "devanagari"),
    l("mn", "Монгол", "Mongolian", "cyrillic"),
    l("bs", "Bosanski", "Bosnian", "latin"),
    l("kk", "Қазақ", "Kazakh", "cyrillic"),
    l("sq", "Shqip", "Albanian", "latin"),
    l("sw", "Kiswahili", "Swahili", "latin"),
    l("gl", "Galego", "Galician", "latin"),
    l("mr", "मराठी", "Marathi", "devanagari"),
    l("pa", "ਪੰਜਾਬੀ", "Punjabi", "gurmukhi"),
    l("si", "සිංහල", "Sinhala", "sinhala"),
    l("km", "ខ្មែរ", "Khmer", "khmer"),
    l("sn", "ChiShona", "Shona", "latin"),
    l("yo", "Yorùbá", "Yoruba", "latin"),
    l("so", "Soomaali", "Somali", "latin"),
    l("af", "Afrikaans", "Afrikaans", "latin"),
    l("oc", "Occitan", "Occitan", "latin"),
    l("ka", "ქართული", "Georgian", "georgian"),
    l("be", "Беларуская", "Belarusian", "cyrillic"),
    l("tg", "Тоҷикӣ", "Tajik", "cyrillic"),
    l("sd", "سنڌي", "Sindhi", "arabic"),
    l("gu", "ગુજરાતી", "Gujarati", "gujarati"),
    l("am", "አማርኛ", "Amharic", "ethiopic"),
    l("yi", "ייִדיש", "Yiddish", "hebrew"),
    l("lo", "ລາວ", "Lao", "lao"),
    l("uz", "Oʻzbekcha", "Uzbek", "latin"),
    l("fo", "Føroyskt", "Faroese", "latin"),
    l("ht", "Kreyòl ayisyen", "Haitian Creole", "latin"),
    l("ps", "پښتو", "Pashto", "arabic"),
    l("tk", "Türkmençe", "Turkmen", "latin"),
    l("mt", "Malti", "Maltese", "latin"),
    l("sa", "संस्कृतम्", "Sanskrit", "devanagari"),
    l("lb", "Lëtzebuergesch", "Luxembourgish", "latin"),
    l("my", "မြန်မာ", "Burmese", "myanmar"),
    l("bo", "བོད་སྐད", "Tibetan", "tibetan"),
    l("tl", "Tagalog", "Tagalog", "latin"),
    l("mg", "Malagasy", "Malagasy", "latin"),
    l("as", "অসমীয়া", "Assamese", "bengali"),
    l("tt", "Татарча", "Tatar", "cyrillic"),
    l("haw", "ʻŌlelo Hawaiʻi", "Hawaiian", "latin"),
    l("ln", "Lingála", "Lingala", "latin"),
    l("ha", "Hausa", "Hausa", "latin"),
    l("ba", "Башҡорт", "Bashkir", "cyrillic"),
    l("jw", "Basa Jawa", "Javanese", "latin"),
    l("su", "Basa Sunda", "Sundanese", "latin"),
];

pub fn find(code: &str) -> Option<&'static Lang> {
    ALL.iter().find(|l| l.code == code)
}

/// Harfin yazı sistemi (yalnız bu dosyadaki sistemler; bilinmeyen `None`).
fn script_of(c: char) -> Option<&'static str> {
    Some(match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF | 0x2BB..=0x2BC => "latin",
        0x370..=0x3FF | 0x1F00..=0x1FFF => "greek",
        0x400..=0x52F | 0x1C80..=0x1C8F => "cyrillic",
        0x530..=0x58F => "armenian",
        0x590..=0x5FF | 0xFB1D..=0xFB4F => "hebrew",
        0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            "arabic"
        }
        0x900..=0x97F => "devanagari",
        0x980..=0x9FF => "bengali",
        0xA00..=0xA7F => "gurmukhi",
        0xA80..=0xAFF => "gujarati",
        0xB80..=0xBFF => "tamil",
        0xC00..=0xC7F => "telugu",
        0xC80..=0xCFF => "kannada",
        0xD00..=0xD7F => "malayalam",
        0xD80..=0xDFF => "sinhala",
        0xE00..=0xE7F => "thai",
        0xE80..=0xEFF => "lao",
        0xF00..=0xFFF => "tibetan",
        0x1000..=0x109F => "myanmar",
        0x10A0..=0x10FF | 0x1C90..=0x1CBF => "georgian",
        0x1200..=0x139F => "ethiopic",
        0x1780..=0x17FF => "khmer",
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => "kana",
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => "hangul",
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F => "han",
        _ => return None,
    })
}

/// Metin seçili dilin yazı sistemine uyuyor mu. Latin harfler her dilde kabul edilir (marka adları:
/// "YouTube'u aç", "Discordを開いて"). Harflerin üçte birinden fazlası başka bir sistemdeyse uymaz:
/// gürültüde Whisper sık sık başka dilde cümle uydurur. Dil bilinmiyorsa her zaman uyar.
pub fn script_ok(text: &str, code: &str) -> bool {
    let Some(lang) = find(code) else { return true };
    let allowed: &[&str] = match lang.script {
        "japanese" => &["kana", "han"],
        "korean" => &["hangul", "han"],
        _ => std::slice::from_ref(&lang.script),
    };
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    let foreign = letters
        .iter()
        .filter(|c| match script_of(**c) {
            Some("latin") => false,
            Some(s) => !allowed.contains(&s),
            None => true,
        })
        .count();
    letters.is_empty() || foreign * 3 <= letters.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liste_tam_ve_tekil() {
        assert_eq!(ALL.len(), 100, "whisper.cpp g_lang");
        let mut c: Vec<&str> = ALL.iter().map(|l| l.code).collect();
        c.sort();
        c.dedup();
        assert_eq!(c.len(), ALL.len(), "yinelenen kod");
    }

    #[test]
    fn yazi_sistemi_denetimi() {
        assert!(script_ok("Google'ı aç", "tr"));
        assert!(
            !script_ok("谢谢大家观看", "tr"),
            "Türkçe seçiliyken Çince uydurma"
        );
        assert!(script_ok("Открой YouTube", "ru"));
        assert!(!script_ok("ご視聴ありがとうございました", "ru"));
        assert!(script_ok("YouTubeを開いて", "ja"));
        assert!(script_ok("유튜브 열어줘", "ko"));
        assert!(!script_ok("Продолжение следует", "ko"));
        assert!(script_ok("افتح يوتيوب", "ar"));
        assert!(script_ok("افتح يوتيوب", "fa"), "aynı yazı sistemi");
        assert!(!script_ok("שלום עולם", "ar"));
        assert!(script_ok("नमस्ते", "hi") && script_ok("नमस्ते", "mr"));
        assert!(script_ok("Γεια σου", "el") && !script_ok("Γεια σου", "ru"));
        assert!(script_ok("anything", "xx"), "bilinmeyen dil engellenmez");
    }
}
