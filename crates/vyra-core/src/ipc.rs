//! Uygulama (mikrofon/arayüz) ile MCP sunucusu arasındaki yerel söz kapısı.
//! MCP sunucusu 127.0.0.1'de rastgele bir porta bağlanır, port + jetonu yalnız kullanıcının okuyabildiği
//! bir dosyaya yazar. Bağlanan ilk satırda jetonu göstermezse kapı kapanır: başka kullanıcılar söz enjekte edemez.
use std::{
    fs,
    io::{self, Write},
    net::TcpStream,
    path::PathBuf,
};

/// `VYRA_DATA_DIR` ile değiştirilebilir (test, taşınabilir kurulum).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("VYRA_DATA_DIR") {
        return d.into();
    }
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home)
            .join("vyra")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/vyra")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join("vyra")
    }
}

/// Veri dizinini oluşturur ve yalnız kullanıcıya açar (0700). İçindeki `windows.json` (açık pencere başlıkları),
/// `focus`, `cursor_pos` gibi durum dosyaları 0644 yazılır; dizin 0755 kalırsa ev dizini kapalı olmayan
/// sistemlerde (ör. 0755 ev dizini) başka kullanıcılar okuyabilir.
pub fn secure_data_dir() {
    let d = data_dir();
    if fs::create_dir_all(&d).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
    }
}

/// Her MCP örneği kendi dosyasını yazar (`ipc/<pid>.txt`): birden çok istemci birbirini ezmez.
fn dir() -> PathBuf {
    data_dir().join("ipc")
}

fn file() -> PathBuf {
    dir().join(format!("{}.txt", std::process::id()))
}

pub fn new_token() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("işletim sistemi rastgelelik kaynağı yok");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Sunucu: port ve jetonu yayınlar (dosya yalnız sahibi tarafından okunabilir). Her çağrı dosyayı
/// yeniden yazar; `send` en son yayınlayan (en son `listen` çağıran) sunucuyu seçer.
pub fn publish(port: u16, token: &str) -> io::Result<()> {
    let f = file();
    fs::create_dir_all(f.parent().unwrap())?;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&f)?
        .write_all(format!("{port}\n{token}\n").as_bytes())?;
    #[cfg(unix)] // dosya önceden daha geniş izinle varsa daralt
    fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

/// Sunucu kapanırken kendi dosyasını siler.
pub fn unpublish() {
    let _ = fs::remove_file(file());
}

/// İstemci (uygulama): söylenen metni en son yayınlayan canlı sunucuya iletir.
/// Ölü sunucuların dosyaları (bağlantı reddi) silinir; canlı sunucu yoksa `NotFound` döner.
pub fn send(text: &str) -> io::Result<()> {
    let mut files: Vec<_> = fs::read_dir(dir())?
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let one_line = text.replace(['\n', '\r'], " ");
    for (_, f) in files {
        let Ok(s) = fs::read_to_string(&f) else {
            continue;
        };
        let mut l = s.lines();
        let (Some(port), Some(token)) = (l.next().and_then(|p| p.parse::<u16>().ok()), l.next())
        else {
            continue;
        };
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(mut c) => return c.write_all(format!("{token}\n{one_line}\n").as_bytes()),
            Err(_) => {
                let _ = fs::remove_file(&f);
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "dinleyen yapay zekâ yok",
    ))
}

#[cfg(test)]
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton_benzersiz_ve_32_karakter() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn dosya_yalniz_sahibine_acik() {
        use std::os::unix::fs::PermissionsExt;
        let _g = crate::ipc::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("vyra-ipc-test-{}", new_token()));
        std::env::set_var("VYRA_DATA_DIR", &d);
        publish(1234, "abc").unwrap();
        let mode = fs::metadata(file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        unpublish();
        assert!(!file().exists());
        let _ = fs::remove_dir_all(d);
    }
}

#[cfg(test)]
mod send_tests {
    use super::{ENV, *};
    use std::io::Read;

    #[test]
    fn en_son_canli_sunucuya_gider_oluleri_siler() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("vyra-ipc-send-{}", new_token()));
        std::env::set_var("VYRA_DATA_DIR", &d);
        fs::create_dir_all(dir()).unwrap();
        // ölü sunucu: dinleyici kapatıldı
        let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = dead.local_addr().unwrap().port();
        drop(dead);
        fs::write(dir().join("1.txt"), format!("{dead_port}\nx\n")).unwrap();
        assert_eq!(send("a").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!dir().join("1.txt").exists(), "ölü dosya silinmeli");
        // canlı sunucu
        let live = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        publish(live.local_addr().unwrap().port(), "tok").unwrap();
        send("merhaba\ndünya").unwrap();
        let mut s = String::new();
        live.accept().unwrap().0.read_to_string(&mut s).unwrap();
        assert_eq!(s, "tok\nmerhaba dünya\n");
        let _ = fs::remove_dir_all(d);
    }

    #[cfg(unix)]
    #[test]
    fn veri_dizini_0700_olur() {
        use std::os::unix::fs::PermissionsExt;
        let _g = crate::ipc::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("vyra-dir-test-{}", new_token()));
        fs::create_dir_all(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("VYRA_DATA_DIR", &d);
        secure_data_dir();
        assert_eq!(
            fs::metadata(&d).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = fs::remove_dir_all(d);
    }
}
