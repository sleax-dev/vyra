//! Kullanıcı ayarları (`<veri>/settings.json`): uygulama yazar, MCP sunucusu (kod görevi) okur.
use crate::ipc::data_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Kullanıcının kayıtlı bir proje klasörü: `code` aracı yalnız bunlarda çalışır.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub path: String,
}

/// Üç kademe: kullanıcı her kademeye kendi modelini atar (modeller istemciye göre değişir).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Tiers {
    /// Gündelik, basit işler (hızlı ve limit dostu).
    pub light: Option<String>,
    /// Orta düzey işler.
    pub medium: Option<String>,
    /// Gerçekten önemli işler.
    pub heavy: Option<String>,
}

impl Tiers {
    pub fn get(&self, level: &str) -> Option<&String> {
        match level {
            "medium" => self.medium.as_ref(),
            "heavy" => self.heavy.as_ref(),
            _ => self.light.as_ref(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Seçili yapay zekâ istemcisi (`clients::KNOWN` kimliği).
    pub client: Option<String>,
    /// Whisper modeli kimliği.
    pub model: Option<String>,
    /// Konuşma dili ("tr", "en"... veya boş: otomatik).
    pub lang: Option<String>,
    /// Sihirbaz tamamlandı mı.
    pub onboarded: bool,
    /// Seçili istemci için kademe modelleri.
    pub tiers: Tiers,
    /// Ses ve ekran kontrolünü hangi kademe yürütür (varsayılan hafif).
    pub control_tier: String,
    /// "auto": ajan işin zorluğuna göre kademe seçer ve gerekirse bir üst kademeye danışır;
    /// "manual": hep kullanıcının seçtiği kademe (`code_tier`), danışma yok.
    pub routing: String,
    /// Elle modda kod görevlerinin kademesi.
    pub code_tier: String,
    /// Otomatik modda bir oturumda en çok kaç kez üst kademeye danışılır (limit koruması).
    pub max_consults: u32,
    pub projects: Vec<Project>,
    /// Kod görevinde kabuk komutları (test, git...) çalışabilsin mi. Kapalıyken yalnız dosya okur/düzenler.
    pub allow_commands: bool,
    /// Kullanıcının özel talimatları (her oturumda ajana verilir).
    pub instructions: String,
    /// Mikrofon aygıtı adı (boşsa sistem varsayılanı).
    pub mic: Option<String>,
    /// PipeWire WebRTC yankı iptali (Linux, isteğe bağlı; varsayılan kapalı). Sistem varsayılan ses cihazını değiştirmez.
    pub echo_cancel: bool,
    /// Mikrofon hep açık: sessiz kalınca (5 dk) dinlemeyi kapatma; uygulama açılınca dinlemeye başla.
    pub always_listen: bool,
    /// Uyanma sözü (varsayılan `"Hey Vyra"`). Boşsa `"Hey Vyra"` kullanılır; kullanıcı kendi dilinde özelleştirebilir (örn. `"Cano"`).
    pub wake_phrase: String,
    /// Uyanma sözü sonrası tekrar isim demeden devam komutu bekleme süresi (saniye; 0 = kapalı, varsayılan 10).
    pub followup_secs: u32,
    /// Üst panelin (dinamik ada) ekranı: `None` / `"auto"` = odaktaki ekranı izle, `"primary"` = ana ekran, `"DP-2"` vb. = sabit monitör.
    pub monitor: Option<String>,
    /// Ajanın gördüğü ekranlar: `"all"` (varsayılan, tüm ekranları görür), `"active"` (yalnız odaktaki ekran), `"pill"` (yalnız panelin ekranı).
    pub vision_scope: String,
    /// Eylem hızı (Skydive'daki Deliberate / Balanced / Fast karşılığı): `"fast"` (varsayılan), `"balanced"`, `"deliberate"`.
    pub action_speed: String,
    /// Canlı imleç süzülmesi, parlama izi, tıklama halkası, imleç altı `"Vyra"` rozeti ve fiziksel fareye dokununca anında duraklatma.
    pub cursor_fx: bool,
    /// Uygulama tema vurgu rengi: `"mono"` (varsayılan), `"cobalt"`, `"violet"`, `"teal"`, `"rose"`, `"amber"`.
    pub accent: String,
    /// Arayüz görünümü: `"dark"` (varsayılan) veya `"light"`.
    pub theme: String,
    /// Arayüz dili: `"en"` veya `"tr"` (boşsa sistem dilinden seçilir).
    pub ui_lang: String,
    /// Bilgisayar açıldığında Vyra'yı arka planda otomatik başlat.
    pub autostart: bool,
}

fn default_ui_lang() -> String {
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(k) {
            let low = v.to_lowercase();
            if low.starts_with("tr") {
                return "tr".into();
            }
            if !low.is_empty() && low != "c" && low != "posix" {
                return "en".into();
            }
        }
    }
    "en".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            client: None,
            model: None,
            lang: None,
            onboarded: false,
            tiers: Tiers::default(),
            control_tier: "light".into(),
            routing: "auto".into(),
            code_tier: "medium".into(),
            max_consults: 8,
            projects: vec![],
            allow_commands: false,
            instructions: String::new(),
            mic: None,
            echo_cancel: false,
            always_listen: true,
            wake_phrase: DEFAULT_WAKE.into(),
            followup_secs: 15,
            monitor: None,
            vision_scope: "all".into(),
            action_speed: "fast".into(),
            cursor_fx: true,
            accent: "mono".into(),
            theme: "dark".into(),
            ui_lang: default_ui_lang(),
            autostart: true,
        }
    }
}

/// Varsayılan uyanma ifadesi.
pub const DEFAULT_WAKE: &str = "Hey Vyra";

fn path() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let s = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Atomik yazma: eşzamanlı okuyan süreç (vyra-mcp / voice) yarım dosya görüp varsayılana düşmesin.
        let tmp = p.with_extension(format!(
            "tmp.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }

    /// Etkin kontrol modeli (elle/otomatik kip ve kademe atamasına göre).
    pub fn active_control_model(&self) -> Option<String> {
        let tier = if self.routing == "manual" {
            self.code_tier.as_str()
        } else {
            self.control_tier.as_str()
        };
        if let Some(m) = self.tiers.get(tier) {
            return Some(m.clone());
        }
        if self.client.as_deref() == Some("claude") {
            return Some(
                match tier {
                    "medium" => "sonnet",
                    "heavy" => "opus",
                    _ => "haiku",
                }
                .into(),
            );
        }
        None
    }

    /// Üst panel ekranı kipi: `"auto"`, `"primary"` veya monitör adı (`"DP-2"`...).
    /// Eski `"all"` değeri panel için `"auto"` sayılır.
    pub fn monitor_mode(&self) -> &str {
        match self
            .monitor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some("all") | None => "auto",
            Some(m) => m,
        }
    }

    /// Ajanın ekran görüşü kapsamı: `"all"`, `"active"` veya `"pill"`.
    pub fn vision_mode(&self) -> &str {
        match self.vision_scope.trim() {
            "active" => "active",
            "pill" => "pill",
            _ => "all",
        }
    }

    /// Eylem hızı kipi: `"fast"`, `"balanced"` veya `"deliberate"`.
    pub fn speed_mode(&self) -> &str {
        match self.action_speed.trim() {
            "deliberate" => "deliberate",
            "balanced" => "balanced",
            _ => "fast",
        }
    }

    /// Tıklama/yazma gecikme çarpanı: tüm modlar hızlı ve akıcı kalır (fast=1×, balanced=1.5×, deliberate=2.5×).
    pub fn speed_multiplier(&self) -> u64 {
        match self.speed_mode() {
            "deliberate" => 3,
            "balanced" => 2,
            _ => 1,
        }
    }

    /// Etkin uyanma sözü: kullanıcı boş veya 2 harften kısa bıraktıysa `"Hey Vyra"` döner.
    pub fn wake_word(&self) -> &str {
        let w = self.wake_phrase.trim();
        if w.chars().filter(|c| c.is_alphanumeric()).count() >= 2 {
            w
        } else {
            DEFAULT_WAKE
        }
    }

    /// Geçerli tema vurgu rengi anahtarı.
    pub fn accent_key(&self) -> &str {
        match self.accent.trim() {
            "cobalt" | "indigo" => "cobalt",
            "violet" => "violet",
            "teal" | "cyan" | "emerald" => "teal",
            "rose" => "rose",
            "amber" => "amber",
            _ => "mono",
        }
    }

    /// Geçerli arayüz görünümü: `"light"` veya `"dark"`.
    pub fn theme_mode(&self) -> &str {
        if self.theme.trim().eq_ignore_ascii_case("light") {
            "light"
        } else {
            "dark"
        }
    }

    /// Geçerli arayüz dili: `"tr"` veya `"en"`.
    pub fn ui_lang_code(&self) -> &str {
        match self.ui_lang.trim().to_lowercase().as_str() {
            "tr" => "tr",
            "en" => "en",
            _ => "en",
        }
    }

    /// Ada (büyük/küçük harf duyarsız) veya yola göre kayıtlı proje.
    pub fn project(&self, key: &str) -> Option<&Project> {
        self.projects
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(key) || p.path == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eksik_alanlar_varsayilanla_dolar() {
        let s: Settings = serde_json::from_str(r#"{"client":"claude","onboarded":true}"#).unwrap();
        assert_eq!(s.routing, "auto");
        assert_eq!(s.wake_word(), "Hey Vyra");
        assert!(s.cursor_fx, "canlı imleç efekti varsayılan açık olmalı");
        assert!(
            !s.echo_cancel,
            "yankı iptali varsayılan kapalı (opt-in) olmalı"
        );
        assert!(s.projects.is_empty() && !s.allow_commands);
        let custom = Settings {
            wake_phrase: "  Cano  ".into(),
            ..Default::default()
        };
        assert_eq!(custom.wake_word(), "Cano");
        let tiny = Settings {
            wake_phrase: "a".into(),
            ..Default::default()
        };
        assert_eq!(tiny.wake_word(), "Hey Vyra");
    }

    #[test]
    fn proje_adla_bulunur() {
        let s = Settings {
            projects: vec![Project {
                name: "Site".into(),
                path: "/x/site".into(),
            }],
            ..Default::default()
        };
        assert!(s.project("site").is_some() && s.project("/x/site").is_some());
        assert!(s.project("baska").is_none());
    }
}
