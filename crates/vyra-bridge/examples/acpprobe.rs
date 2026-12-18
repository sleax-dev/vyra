//! Geliştirme aracı: `acpprobe <komut...> -- <istem>`: ACP istemcisini başlatır, Vyra MCP'sini verir, istemi gönderir.
use vyra_bridge::{Bridge, McpServer};
#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let i = a.iter().position(|x| x == "--").expect("-- ayırıcısı");
    let cmd: Vec<&str> = a[..i].iter().map(String::as_str).collect();
    let prompt = a[i + 1..].join(" ");
    let mcp = McpServer {
        name: "vyra".into(),
        command: std::fs::canonicalize("target/debug/vyra-mcp")
            .unwrap()
            .display()
            .to_string(),
        args: vec![],
    };
    let work = vyra_core::ipc::data_dir().join("workspace");
    std::fs::create_dir_all(&work).unwrap();
    let cwd = work.display().to_string();
    let t = std::time::Instant::now();
    let (bridge, mut rx) = match Bridge::start(&cmd, &cwd, &mcp).await {
        Ok(x) => x,
        Err(e) => return println!("BAŞLATILAMADI: {e:#}"),
    };
    println!("oturum açıldı ({:?})", t.elapsed());
    tokio::spawn(async move {
        while let Some(u) = rx.recv().await {
            println!("  olay: {u:?}");
        }
    });
    match tokio::time::timeout(std::time::Duration::from_secs(90), bridge.prompt(&prompt)).await {
        Ok(Ok(r)) => println!("bitti: {r} ({:?})", t.elapsed()),
        Ok(Err(e)) => println!("istem hatası: {e:#}"),
        Err(_) => println!("90 sn zaman aşımı"),
    }
}
