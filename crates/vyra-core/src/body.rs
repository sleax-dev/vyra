//! "Beden": ekranı gözlemleyip girdi veren işletim sistemi katmanının ortak arayüzü.
//! Araçlar küçük modeller için metin öncelikli: öğeler numaralanır, koordinat yedek yoldur.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// Etkin bir ekran (monitör): mantıksal konum ve boyut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

/// Erişilebilirlik ağacından bir öğe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    pub role: String,
    pub name: String,
    /// Ekran koordinatları (sol üst x, y, genişlik, yükseklik); bilinmiyorsa `None`.
    pub rect: Option<(i32, i32, i32, i32)>,
    /// Metin alanlarının (parola hariç) içeriği; yoksa `None`.
    pub text: Option<String>,
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {} \"{}\"", self.id, self.role, self.name)?;
        if let Some(v) = &self.text {
            write!(f, " = \"{v}\"")?;
        }
        if let Some((x, y, w, h)) = self.rect {
            write!(f, " ({x},{y},{w},{h})")?;
        }
        Ok(())
    }
}

pub type BodyResult<T> = Result<T, String>;

/// Küçültülmüş ekran görüntüsü. Görüntüdeki (px, py) noktası ekranda
/// `(origin.0 + px*scale, origin.1 + py*scale)` koordinatına denk gelir (`click`/`hover`/`drag` bu uzayda).
#[derive(Clone, Debug)]
pub struct Shot {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin: (i32, i32),
    pub scale: f64,
    /// Yakalanan monitör adı (`None` = tüm masaüstü).
    pub monitor: Option<String>,
}

/// Her işletim sistemi bu arayüzü uygular. Yöntemler engelleyicidir (MCP tarafı `spawn_blocking` ile çağırır).
pub trait Body: Send + Sync {
    /// Etkin monitörler listesi.
    fn monitors(&self) -> BodyResult<Vec<Monitor>>;
    /// Bir veya daha fazla ekran görüntüsü döner: `"all"` (veya çoklu ekranda varsayılan) iken 1–3 monitörün
    /// her birini ayrı net kare olarak, 4+ monitörde birleşik genel görünüm olarak; belirli monitör adında o monitörü yüksek netlikte verir.
    fn screenshots(&self, monitor: Option<&str>) -> BodyResult<Vec<Shot>>;
    /// Belirli küresel ekran bölgesini 1:1 doğal çözünürlükte yakınlaştırarak çeker (küçük simgeler ve kesin tıklama için).
    fn screenshot_crop(&self, region: (i32, i32, i32, i32)) -> BodyResult<Shot> {
        let _ = region;
        Err(nope())
    }
    /// Etkin uygulamanın (veya `app` adlı uygulamanın) öğelerini numaralı metin olarak verir.
    /// `query` verilirse yalnız adında/metninde eşleşen öğeler derinlemesine aranır.
    fn snapshot(
        &self,
        app: Option<&str>,
        query: Option<&str>,
        max_nodes: usize,
    ) -> BodyResult<Vec<Node>>;
    /// Öğeye (merkezine) veya koordinata tıklar.
    fn click(&self, target: Target, button: Button) -> BodyResult<()>;
    /// İmleci tıklamadan öğeye veya koordinata taşır (hover menüleri, ses çubuğu vb.).
    fn hover(&self, target: Target) -> BodyResult<()>;
    /// Bir noktadan diğerine sol tuş basılı sürükler (kaydırıcı, ses çubuğu, pencere).
    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> BodyResult<()>;
    fn type_text(&self, text: &str) -> BodyResult<()>;
    /// `ctrl+l`, `Enter`, `alt+Tab` gibi tuş birleşimi.
    fn key(&self, combo: &str) -> BodyResult<()>;
    fn scroll(&self, dir: Dir, amount: u32) -> BodyResult<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Id(u32),
    Xy(i32, i32),
}

/// Bu işletim sisteminde henüz uygulanmamış beden.
pub struct NoBody;

impl Body for NoBody {
    fn monitors(&self) -> BodyResult<Vec<Monitor>> {
        Err(nope())
    }
    fn screenshots(&self, _: Option<&str>) -> BodyResult<Vec<Shot>> {
        Err(nope())
    }
    fn snapshot(&self, _: Option<&str>, _: Option<&str>, _: usize) -> BodyResult<Vec<Node>> {
        Err(nope())
    }
    fn click(&self, _: Target, _: Button) -> BodyResult<()> {
        Err(nope())
    }
    fn hover(&self, _: Target) -> BodyResult<()> {
        Err(nope())
    }
    fn drag(&self, _: (i32, i32), _: (i32, i32)) -> BodyResult<()> {
        Err(nope())
    }
    fn type_text(&self, _: &str) -> BodyResult<()> {
        Err(nope())
    }
    fn key(&self, _: &str) -> BodyResult<()> {
        Err(nope())
    }
    fn scroll(&self, _: Dir, _: u32) -> BodyResult<()> {
        Err(nope())
    }
}

fn nope() -> String {
    "Bu işletim sisteminde ekran kontrolü henüz uygulanmadı".into()
}

/// "ctrl+shift+t" gibi bir birleşimi (değiştiriciler, tuş) olarak ayırır; küçük harfe çevirir.
pub fn parse_combo(combo: &str) -> Option<(Vec<String>, String)> {
    let mut parts: Vec<String> = combo.split('+').map(|p| p.trim().to_lowercase()).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let key = parts.pop()?;
    Some((parts, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_ayristirma() {
        assert_eq!(
            parse_combo("Ctrl+Shift+T"),
            Some((vec!["ctrl".into(), "shift".into()], "t".into()))
        );
        assert_eq!(parse_combo("Enter"), Some((vec![], "enter".into())));
        assert_eq!(parse_combo("ctrl++"), None);
        assert_eq!(parse_combo(""), None);
    }

    #[test]
    fn dugum_metni() {
        let n = Node {
            id: 3,
            role: "button".into(),
            name: "Kaydet".into(),
            rect: Some((10, 20, 80, 24)),
            text: None,
        };
        assert_eq!(n.to_string(), "[3] button \"Kaydet\" (10,20,80,24)");
        let e = Node {
            text: Some("12".into()),
            rect: None,
            ..n
        };
        assert_eq!(e.to_string(), "[3] button \"Kaydet\" = \"12\"");
    }

    #[test]
    fn nobody_hata_verir() {
        assert!(NoBody.key("a").is_err());
    }
}
