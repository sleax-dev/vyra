//! Sihirbazın izin adımı: durum denetimi ve (kullanıcı onayıyla) düzeltme.
use serde::Serialize;

#[derive(Serialize)]
pub struct Perm {
    id: &'static str,
    title: &'static str,
    why: &'static str,
    /// "ok": hazır, "todo": işlem gerekli, "info": bilgi (ilk kullanımda sorulur).
    state: &'static str,
    /// "todo" ise kullanıcıya gösterilecek ipucu.
    hint: Option<String>,
    /// Uygulamanın tek tıkla düzeltebildiği mi.
    fixable: bool,
}

#[tauri::command]
pub async fn check_permissions() -> Vec<Perm> {
    let mut v = Vec::new();
    v.push(mic());
    #[cfg(target_os = "linux")]
    {
        v.push(uinput());
        v.push(a11y().await);
        v.push(Perm {
            id: "screen",
            title: "Ekran görüntüsü",
            why: "Yapay zekâ ekranını görebilsin diye.",
            state: "info",
            hint: Some("İlk kullanımda masaüstü bir onay penceresi gösterir.".into()),
            fixable: false,
        });
    }
    #[cfg(not(target_os = "linux"))]
    v.push(Perm {
        id: "os",
        title: "Ekran ve giriş izinleri",
        why: "Ekranı görmek ve tıklamak için.",
        state: "info",
        hint: Some("Bu işletim sistemi için adım henüz yok.".into()),
        fixable: false,
    });
    v
}

fn mic() -> Perm {
    let ok = vyra_audio::has_input();
    Perm {
        id: "mic",
        title: "Mikrofon",
        why: "Sesini dinlemek için. Ses cihazından çıkmaz, yerelde metne çevrilir.",
        state: if ok { "ok" } else { "todo" },
        hint: (!ok).then(|| "Bir mikrofon bulunamadı. Takıp sistem ayarlarından seç.".into()),
        fixable: false,
    }
}

#[cfg(target_os = "linux")]
fn uinput() -> Perm {
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/uinput")
        .is_ok();
    Perm {
        id: "uinput",
        title: "Klavye ve fare kontrolü",
        why: "Yapay zekânın senin yerine tıklayıp yazabilmesi için sanal bir giriş aygıtı gerekir.",
        state: if ok { "ok" } else { "todo" },
        hint: (!ok).then(|| "/dev/uinput erişimi yok: kullanıcıyı `input` grubuna ekle (sudo usermod -aG input $USER) ve oturumu yeniden aç.".into()),
        fixable: false,
    }
}

#[cfg(target_os = "linux")]
async fn a11y() -> Perm {
    let on = tauri::async_runtime::spawn_blocking(vyra_body::a11y::is_enabled_blocking)
        .await
        .unwrap_or(false);
    Perm {
        id: "a11y",
        title: "Erişilebilirlik desteği",
        why: "Ekrandaki düğme ve metinleri adlarıyla görebilmek için. Açıkken bazı uygulamalar biraz daha çok işlemci kullanır.",
        state: if on { "ok" } else { "todo" },
        hint: None,
        fixable: !on,
    }
}

/// Kullanıcı onayladığında çağrılır.
#[tauri::command]
pub async fn fix_permission(id: String) -> Result<(), String> {
    match id.as_str() {
        #[cfg(target_os = "linux")]
        "a11y" => {
            tauri::async_runtime::spawn_blocking(|| vyra_body::a11y::set_enabled_blocking(true))
                .await
                .map_err(|e| e.to_string())?
        }
        _ => Err("bu izin otomatik düzeltilemiyor".into()),
    }
}
