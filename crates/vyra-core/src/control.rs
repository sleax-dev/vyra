//! `vyra-app` yerel kontrol kapısı (çapraz platform, jetonlu 127.0.0.1 TCP NDJSON).
//! Harici yapay zekâ istemcileri (Antigravity, Claude Code, Gemini CLI, opencode, betikler...)
//! `vyra-mcp` veya CLI üzerinden çalışan `vyra-app` örneğine görev devredebilir, durum sorabilir
//! veya çalışan görevi durdurabilir — Vyra uygulamasında hangi yapay zekâ seçili olursa olsun.
use crate::ipc::{data_dir, new_token};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

/// Tek bir RPC isteği satırının üst sınırı (64 KiB).
pub const MAX_LINE_BYTES: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub version: String,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Status,
    Dispatch {
        text: String,
        #[serde(default)]
        source: Option<String>,
        #[serde(default = "default_true")]
        wait: bool,
        #[serde(default)]
        timeout_secs: Option<u64>,
    },
    Stop,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub token: String,
    #[serde(flatten)]
    pub cmd: Command,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Response {
    pub ok: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub reply: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl Response {
    pub fn ok(status: impl Into<String>, reply: impl Into<String>) -> Self {
        Self {
            ok: true,
            status: status.into(),
            reply: reply.into(),
            ..Default::default()
        }
    }

    pub fn err(status: impl Into<String>, reply: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: status.into(),
            reply: reply.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug)]
pub enum ControlError {
    NotRunning,
    Unauthorized,
    Timeout,
    Io(String),
}

impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ControlError::NotRunning => write!(f, "Vyra uygulaması şu an çalışmıyor"),
            ControlError::Unauthorized => write!(f, "Vyra kontrol jetonu doğrulanamadı"),
            ControlError::Timeout => write!(f, "Vyra yanıt süresi doldu"),
            ControlError::Io(e) => write!(f, "{e}"),
        }
    }
}

pub fn endpoint_path() -> PathBuf {
    data_dir().join("control.json")
}

/// Sabit zamanlı bayt karşılaştırması (jeton doğrulama).
pub fn token_matches(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Çalışan `vyra-app` kontrol kapısı bilgilerini yalnız sahibinin okuyabileceği (`0600`) dosyaya atomik yazar.
pub fn publish(port: u16, token: &str) -> io::Result<()> {
    let path = endpoint_path();
    publish_at(&path, port, token)
}

fn publish_at(path: &Path, port: u16, token: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let ep = Endpoint {
        port,
        token: token.to_string(),
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let json = serde_json::to_string_pretty(&ep).map_err(io::Error::other)?;
    let tmp = path.with_extension(format!("tmp.{}.{}", ep.pid, new_token()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&tmp)?.write_all(json.as_bytes())?;
    #[cfg(unix)]
    fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Çıkışta yalnız bu sürecin yazdığı `control.json` dosyasını kaldırır (yeniden başlatma yarışını önler).
pub fn unpublish() {
    let path = endpoint_path();
    if let Ok(ep) = read_endpoint_at(&path) {
        if ep.pid == std::process::id() {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn read_endpoint() -> Result<Endpoint, ControlError> {
    read_endpoint_at(&endpoint_path())
}

fn read_endpoint_at(path: &Path) -> Result<Endpoint, ControlError> {
    let raw = fs::read_to_string(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            ControlError::NotRunning
        } else {
            ControlError::Io(e.to_string())
        }
    })?;
    serde_json::from_str(&raw).map_err(|e| ControlError::Io(format!("control.json bozuk: {e}")))
}

/// İstemci: çalışan `vyra-app` kontrol kapısına tek istek gönderir ve yanıtı okur.
pub fn call(cmd: Command, timeout: Duration) -> Result<Response, ControlError> {
    let ep = read_endpoint()?;
    call_endpoint(&ep, cmd, timeout)
}

pub fn call_endpoint(
    ep: &Endpoint,
    cmd: Command,
    timeout: Duration,
) -> Result<Response, ControlError> {
    let addr = SocketAddr::from(([127, 0, 0, 1], ep.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| {
        if matches!(
            e.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut
        ) {
            ControlError::NotRunning
        } else {
            ControlError::Io(e.to_string())
        }
    })?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_read_timeout(Some(timeout));
    let req = Request {
        token: ep.token.clone(),
        cmd,
    };
    let mut payload = serde_json::to_string(&req).map_err(|e| ControlError::Io(e.to_string()))?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| ControlError::Io(e.to_string()))?;
    let _ = stream.flush();

    let mut line = String::new();
    let mut limited = BufReader::new(&stream).take((MAX_LINE_BYTES * 4) as u64);
    let n = limited.read_line(&mut line).map_err(|e| {
        if matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ) {
            ControlError::Timeout
        } else {
            ControlError::Io(e.to_string())
        }
    })?;
    if n == 0 {
        return Err(ControlError::Unauthorized);
    }
    serde_json::from_str::<Response>(line.trim())
        .map_err(|e| ControlError::Io(format!("geçersiz yanıt: {e}")))
}

/// Kısa durum sorgusu (2 sn zaman aşımı).
pub fn status() -> Result<Response, ControlError> {
    call(Command::Status, Duration::from_secs(2))
}

/// Görev devretme yardımcısı.
pub fn dispatch(
    text: impl Into<String>,
    source: Option<String>,
    wait: bool,
    timeout_secs: u64,
) -> Result<Response, ControlError> {
    let clamped = timeout_secs.clamp(5, 600);
    let read_timeout = if wait {
        Duration::from_secs(clamped.saturating_add(15))
    } else {
        Duration::from_secs(10)
    };
    call(
        Command::Dispatch {
            text: text.into(),
            source,
            wait,
            timeout_secs: Some(clamped),
        },
        read_timeout,
    )
}

/// Çalışan Vyra görevini durdurur.
pub fn stop() -> Result<Response, ControlError> {
    call(Command::Stop, Duration::from_secs(3))
}

/// Sunucu: 127.0.0.1 üzerinde rastgele port dinler, `control.json` yayınlar ve her bağlantıyı işleyiciye iletir.
pub fn start_server<F>(handler: F) -> io::Result<Endpoint>
where
    F: Fn(Command) -> Response + Send + Sync + 'static,
{
    start_server_at(&endpoint_path(), handler)
}

fn start_server_at<F>(path: &Path, handler: F) -> io::Result<Endpoint>
where
    F: Fn(Command) -> Response + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let token = new_token();
    publish_at(path, port, &token)?;
    let ep = Endpoint {
        port,
        token: token.clone(),
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let handler = std::sync::Arc::new(handler);
    std::thread::Builder::new()
        .name("vyra-control-rpc".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(stream) = incoming else { continue };
                let token = token.clone();
                let handler = handler.clone();
                std::thread::spawn(move || handle_connection(stream, &token, &*handler));
            }
        })?;
    Ok(ep)
}

fn handle_connection<F>(mut stream: TcpStream, expected_token: &str, handler: &F)
where
    F: Fn(Command) -> Response,
{
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    let read = BufReader::new(&stream)
        .take((MAX_LINE_BYTES + 1) as u64)
        .read_line(&mut line);
    let Ok(n) = read else { return };
    if n == 0 || n > MAX_LINE_BYTES {
        return;
    }
    let Ok(req) = serde_json::from_str::<Request>(line.trim()) else {
        let _ = write_response(&mut stream, &Response::err("bad_request", "geçersiz JSON"));
        return;
    };
    if !token_matches(&req.token, expected_token) {
        return; // yetkisiz bağlantı sessizce kapatılır
    }
    let resp = handler(req.cmd);
    let _ = write_response(&mut stream, &resp);
}

fn write_response(stream: &mut TcpStream, resp: &Response) -> io::Result<()> {
    let mut s = serde_json::to_string(resp).map_err(io::Error::other)?;
    s.push('\n');
    stream.write_all(s.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton_karsilastirma_dogru_ve_yanlis() {
        assert!(token_matches("abc123", "abc123"));
        assert!(!token_matches("abc123", "abc124"));
        assert!(!token_matches("abc123", "abc12"));
    }

    #[test]
    fn sunucu_jetonu_dogrular_ve_komut_calistirir() {
        let d = std::env::temp_dir().join(format!("vyra-ctrl-test-{}", new_token()));
        let ep_file = d.join("control.json");

        let ep = start_server_at(&ep_file, |cmd| match cmd {
            Command::Status => Response {
                ok: true,
                status: "idle".into(),
                reply: "hazır".into(),
                client: Some("claude".into()),
                busy: Some(false),
                pid: Some(std::process::id()),
                ..Default::default()
            },
            Command::Dispatch { text, source, .. } => Response {
                ok: true,
                status: "ok".into(),
                reply: format!("yapıldı: {text} ({})", source.unwrap_or_default()),
                via: Some("agent".into()),
                ..Default::default()
            },
            Command::Stop => Response::ok("stopped", "durduruldu"),
        })
        .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&ep_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "control.json yalnız sahibine açık olmalı");
        }

        // Diskteki dosyadan okunan uç nokta ile Status + Dispatch + Stop
        let loaded = read_endpoint_at(&ep_file).unwrap();
        assert_eq!(loaded, ep);

        let st = call_endpoint(&loaded, Command::Status, Duration::from_secs(2)).unwrap();
        assert!(st.ok && st.status == "idle" && st.client.as_deref() == Some("claude"));

        let r = call_endpoint(
            &loaded,
            Command::Dispatch {
                text: "Spotify aç".into(),
                source: Some("antigravity".into()),
                wait: true,
                timeout_secs: Some(15),
            },
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(r.ok && r.reply == "yapıldı: Spotify aç (antigravity)");

        let sp = call_endpoint(&loaded, Command::Stop, Duration::from_secs(2)).unwrap();
        assert!(sp.ok && sp.status == "stopped");

        // Yanlış jeton reddedilir
        let bad = Endpoint {
            token: "00000000000000000000000000000000".into(),
            ..ep
        };
        assert!(matches!(
            call_endpoint(&bad, Command::Status, Duration::from_secs(2)),
            Err(ControlError::Unauthorized)
        ));

        fs::remove_file(&ep_file).unwrap();
        assert!(matches!(
            read_endpoint_at(&ep_file),
            Err(ControlError::NotRunning)
        ));

        let _ = fs::remove_dir_all(d);
    }
}
