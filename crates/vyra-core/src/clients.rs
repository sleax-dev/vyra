//! Bilinen yapay zekâ istemcileri, kurulum/giriş rehberleri ve kurulu olup olmadıklarının tespiti.
use std::{env, path::PathBuf};

/// Söylenen metin istemciye nasıl ulaşır (ACP veya kalıcı stream-json).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// ACP köprüsüyle itilir, boşta maliyet yok.
    Acp,
    /// Kalıcı akış kipi: Vyra istemcinin kendi CLI'sını (Claude Code) arka planda sürer, anında iter.
    Stream,
}

#[derive(Clone, Debug)]
pub struct Client {
    pub id: &'static str,
    pub name: &'static str,
    /// PATH'te aranacak çalıştırılabilir ad.
    pub bin: &'static str,
    pub delivery: Delivery,
    /// Hesapsız, anahtarsız yerel modelle (Ollama) çalışabildiği belgelenmiş mi.
    pub free_local: bool,
    /// Kısa maliyet / hesap etiketi (herkesin anlayacağı dilde).
    pub tier_badge: &'static str,
    /// Normal kullanıcılar için tek satırlık sade açıklama.
    pub summary: &'static str,
    /// Resmî web sayfası / kurulum rehberi.
    pub docs_url: &'static str,
    /// Vyra içinden tek tıkla resmî kurulum destekliyor mu.
    pub auto_install: bool,
    /// ACP sunucusunu başlatan komut (`Delivery::Acp` ise dolu).
    pub acp: &'static [&'static str],
}

pub const KNOWN: &[Client] = &[
    Client {
        id: "antigravity",
        name: "Antigravity",
        bin: "agy",
        delivery: Delivery::Acp,
        free_local: false,
        tier_badge: "Ücretsiz Google",
        summary: "Standart Google hesabınla ücretsiz başlar (kredi kartı gerekmez); kurulum sonrası tarayıcıdan giriş yapılır.",
        docs_url: "https://antigravity.google",
        auto_install: true,
        acp: &["agy", "acp"],
    },
    Client {
        id: "gemini",
        name: "Gemini CLI",
        bin: "gemini",
        delivery: Delivery::Acp,
        free_local: false,
        tier_badge: "Ücretsiz Google",
        summary: "Kişisel Google hesabınla yüksek günlük ücretsiz limit sunar; tek tıkla kurulur, tarayıcıdan bağlanır.",
        docs_url: "https://github.com/google-gemini/gemini-cli",
        auto_install: true,
        acp: &["gemini", "--acp"],
    },
    Client {
        id: "claude",
        name: "Claude Code",
        bin: "claude",
        delivery: Delivery::Stream,
        free_local: false,
        tier_badge: "Abonelik",
        summary: "Claude Pro / Max / Team aboneliğiyle en yüksek masaüstü ve kod doğruluğu; akıllı model kademelemesiyle limitini korur.",
        docs_url: "https://claude.ai/download",
        auto_install: true,
        acp: &[],
    },
    Client {
        id: "opencode",
        name: "opencode",
        bin: "opencode",
        delivery: Delivery::Acp,
        free_local: true,
        tier_badge: "Ücretsiz yerel",
        summary: "Hesap veya anahtar gerekmeden Ollama ile %100 çevrimdışı çalışabilir; dilersen bulut modellerine de bağlanır.",
        docs_url: "https://opencode.ai",
        auto_install: true,
        acp: &["opencode", "acp"],
    },
    Client {
        id: "qwen",
        name: "Qwen Code",
        bin: "qwen",
        delivery: Delivery::Acp,
        free_local: false,
        tier_badge: "Ücretsiz hesap",
        summary: "Ücretsiz Qwen hesabıyla tarayıcıdan giriş yapılarak kullanılır; günlük yüksek ücretsiz kota sunar.",
        docs_url: "https://github.com/QwenLM/qwen-code",
        auto_install: true,
        acp: &["qwen", "--acp"],
    },
    Client {
        id: "goose",
        name: "Goose",
        bin: "goose",
        delivery: Delivery::Acp,
        free_local: true,
        tier_badge: "Ücretsiz yerel",
        summary: "Açık kaynaklı asistan; yerel Ollama modelleriyle tamamen ücretsiz ve gizlilik odaklı çalışır.",
        docs_url: "https://block.github.io/goose",
        auto_install: true,
        acp: &["goose", "acp"],
    },
];

/// Kullanıcının kurulumdan hemen sonra yeniden başlatma/PATH düzenlemesi gerektirmeden bulunması için ek dizinler.
fn extra_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(not(windows))]
    {
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            for rel in [
                ".local/bin",
                ".antigravity/bin",
                ".opencode/bin",
                ".claude/local",
                ".claude/bin",
                ".npm-global/bin",
                ".cargo/bin",
                ".volta/bin",
                ".bun/bin",
                "bin",
            ] {
                dirs.push(home.join(rel));
            }
        }
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(windows)]
    {
        if let Some(up) = env::var_os("USERPROFILE").map(PathBuf::from) {
            for rel in [
                ".local\\bin",
                ".antigravity\\bin",
                ".opencode\\bin",
                ".claude\\local",
                ".cargo\\bin",
            ] {
                dirs.push(up.join(rel));
            }
        }
        if let Some(app) = env::var_os("APPDATA").map(PathBuf::from) {
            dirs.push(app.join("npm"));
        }
        if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local.join("Microsoft\\WinGet\\Links"));
            dirs.push(local.join("Programs\\Claude"));
            dirs.push(local.join("Programs\\Antigravity\\bin"));
        }
    }
    dirs
}

/// `bin` PATH üzerinde veya standart kullanıcı kurulum dizinlerinde çalıştırılabilir dosya olarak varsa yolunu verir.
pub fn which(bin: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    if let Some(path_os) = env::var_os("PATH") {
        if let Some(found) = env::split_paths(&path_os).find_map(|dir| {
            exts.iter()
                .map(|e| dir.join(format!("{bin}{e}")))
                .find(|p| p.is_file())
        }) {
            return Some(found);
        }
    }
    extra_bin_dirs().into_iter().find_map(|dir| {
        exts.iter()
            .map(|e| dir.join(format!("{bin}{e}")))
            .find(|p| p.is_file())
    })
}

/// Bilinen her istemci ve bulunduğu yol (yoksa `None`).
pub fn detect() -> Vec<(&'static Client, Option<PathBuf>)> {
    KNOWN.iter().map(|c| (c, which(c.bin))).collect()
}

/// ID'ye göre bilinen istemci kaydı.
pub fn by_id(id: &str) -> Option<&'static Client> {
    KNOWN.iter().find(|c| c.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_var_olan_ve_olmayan() {
        let sh = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(which(sh).is_some());
        assert!(which("vyra-yok-boyle-bir-program").is_none());
    }

    #[test]
    fn acp_komutu_yalniz_acp_istemcilerinde_dolu() {
        for c in KNOWN {
            assert_eq!(c.delivery == Delivery::Acp, !c.acp.is_empty(), "{}", c.id);
            assert!(c.docs_url.starts_with("https://"), "{}", c.id);
            assert!(
                !c.tier_badge.is_empty() && !c.summary.is_empty(),
                "{}",
                c.id
            );
        }
    }

    #[test]
    fn idler_benzersiz() {
        let mut ids: Vec<_> = KNOWN.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KNOWN.len());
    }
}
