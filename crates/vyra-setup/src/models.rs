//! İndirilebilir ses (STT) modelleri: sabit adres, SHA-256, boyut, lisans. Değerler Hugging Face API'sinden
//! (2026-12-16, `lfs.oid`) okundu; adres `main`'i izler ama hash sabit olduğundan değişirse indirme reddedilir.
use crate::download::Item;

pub struct Model {
    pub id: &'static str,
    pub label: &'static str,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub license: &'static str,
}

const BASE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

pub const WHISPER: &[Model] = &[
    Model {
        id: "base-q5_1",
        label: "Hızlı (zayıf makineler, Türkçede yetersiz)",
        file: "ggml-base-q5_1.bin",
        size: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        license: "MIT (OpenAI Whisper)",
    },
    Model {
        id: "small-q5_1",
        label: "Dengeli (Türkçe için önerilen, ~1 sn)",
        file: "ggml-small-q5_1.bin",
        size: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        license: "MIT (OpenAI Whisper)",
    },
    Model {
        id: "large-v3-turbo-q5_0",
        label: "En iyi doğruluk (ekran kartı yoksa ~4 sn)",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        license: "MIT (OpenAI Whisper)",
    },
];

/// Konuşma/gürültü ayırıcı (Silero VAD v5.1.2, ggml): her cümle Whisper'a gitmeden önce bununla doğrulanır.
pub const VAD: Model = Model {
    id: "silero-v5.1.2",
    label: "Ses algılama (gürültü ayıklama)",
    file: "ggml-silero-v5.1.2.bin",
    size: 885_098,
    sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf",
    license: "MIT (Silero)",
};

impl Model {
    pub fn url(&self) -> String {
        if self.id == VAD.id {
            return format!(
                "https://huggingface.co/ggml-org/whisper-vad/resolve/main/{}",
                self.file
            );
        }
        format!("{BASE}{}", self.file)
    }
    /// `download` için öğe; `url` dışarıda tutulmalı (ömrü için).
    pub fn item<'a>(&'a self, url: &'a str) -> Item<'a> {
        Item {
            url,
            sha256: self.sha256,
        }
    }
}

pub fn find(id: &str) -> Option<&'static Model> {
    WHISPER
        .iter()
        .find(|m| m.id == id)
        .or((id == VAD.id).then_some(&VAD))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn katalog_gecerli() {
        for m in WHISPER {
            assert_eq!(m.sha256.len(), 64, "{}", m.id);
            assert!(
                m.sha256
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "{}",
                m.id
            );
            assert!(m.url().starts_with("https://"), "{}", m.id);
            assert!(m.size > 1_000_000);
        }
        assert_eq!(VAD.sha256.len(), 64);
        assert!(
            VAD.url().contains("whisper-vad")
                && find("small-q5_1").is_some()
                && find("yok").is_none()
        );
    }
}
