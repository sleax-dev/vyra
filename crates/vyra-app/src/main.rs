use vyra_core::LockExt;
mod aec;
#[cfg(target_os = "linux")]
mod blur;
mod confirm_card;
#[cfg(target_os = "linux")]
mod input_region;
mod installer;
mod kwin;
mod memory_cmds;
mod overlay_ctl;
#[cfg(target_os = "linux")]
mod overlay_linux;
mod perms;
mod prompt;
mod voice;
mod wizard;

use prompt::{
    context_header, is_complex_task, is_correction_signal, is_uncertain_confusion, system_prompt,
};
pub use prompt::{interrupt, is_uncertain_noise, tool_label};

use serde_json::json;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, PhysicalPosition, State};
use vyra_bridge::{claude, Agent, Bridge, Update};
use vyra_core::{
    clients::{self, Delivery},
    settings::Settings,
};

pub type LoadedModel = Option<(&'static str, Arc<vyra_stt::Transcriber>)>;

/// Bir ajan turunun sonucu (harici kontrol kapısı bekleyenlerine iletilir).
#[derive(Clone, Debug)]
pub struct TurnOutcome {
    pub ok: bool,
    pub status: String,
    pub via: String,
    pub reply: String,
}

/// Çalışan tur ve onu beklerken söylenenler. Tek kilit altında: tur biterken gelen söz kaybolmaz.
#[derive(Default)]
pub struct Turn {
    running: bool,
    queue: Vec<String>,
    waiters: Vec<std::sync::mpsc::Sender<TurnOutcome>>,
}

#[derive(Default)]
pub struct App {
    agent: Mutex<Option<Arc<Agent>>>,
    /// İş sürerken söylenen ek sözler kuyruğa girer, tur bitince tek mesaj olarak gider (her istemcide aynı).
    turn: Arc<Mutex<Turn>>,
    /// ACP istemcilerinde ilk söze eklenen oturum talimatı (Claude'da sistem istemiyle gider).
    preamble: Mutex<Option<String>>,
    pub voice: Mutex<Option<voice::Session>>,
    /// Yüklü Whisper modeli (kimliğiyle), her seferinde yeniden yüklenmesin diye.
    pub stt: Arc<Mutex<LoadedModel>>,
    /// Silero ses ayırıcı (yüklüyse), cümleler Whisper'dan önce bundan geçer.
    pub gate: Arc<Mutex<Option<Arc<vyra_stt::SpeechGate>>>>,
    /// Hızlı yolda Vyra'nın kendisinin yaptıkları: ajana sonraki mesajla bildirilir (bağlamı kopmasın).
    notes: Mutex<Vec<String>>,
    /// Durdur her basıldığında artar. Öncesinde söylenmiş ama işlenmemiş söz, kuyruk ve geç gelen yanıt atılır.
    pub epoch: std::sync::atomic::AtomicU64,
    /// Mevcut ajan oturumundaki tur sayısı (eski ekran görüntüleri limiti şişirmesin diye otomatik tazelenir).
    session_turns: std::sync::atomic::AtomicU32,
    /// Son ajan turunun zamanı (uzun boşta kalınca taze oturum açılır).
    last_turn: Mutex<Option<std::time::Instant>>,
    /// Otomatik kipte kullanıcı düzeltmesinde geçici olarak orta kademeye (ör. Sonnet) çıkıldı mı.
    elevated_model: std::sync::atomic::AtomicBool,
}

impl App {
    pub fn push_note(&self, note: String) {
        self.notes.lock_safe().push(note);
    }
}

/// Şu anki durdurma kuşağı.
pub fn epoch(app: &tauri::AppHandle) -> u64 {
    app.state::<App>()
        .epoch
        .load(std::sync::atomic::Ordering::SeqCst)
}

/// Modele gitmeden yapılabilen istekler (medya, ses, uygulama/site/klasör açma). Yapıldıysa kısa yanıt döner.
/// Olmazsa `None`: istek ajana gider (ekrandan yapmayı dener), kullanıcı "yapamadım"da kalmaz.
/// `busy`: ajan çalışırken yalnız medya/ses yapılır; uygulama açmak odağı çalıp ajanın yazdığı
/// yeri değiştirebileceği için o istek kuyruğa (ajana) gider.
fn local(text: &str, busy: bool, allow_followup_media: bool) -> Option<String> {
    if let Some(a) = vyra_core::clock::answer(text) {
        return Some(a);
    }
    if let Some((m, target)) = vyra_core::media::intent(text) {
        return vyra_core::media::run_with_app(m, target, None).ok();
    }
    if allow_followup_media && vyra_core::media::playing() {
        if let Some((m, target)) = vyra_core::media::followup_intent(text) {
            return vyra_core::media::run_with_app(m, target, None).ok();
        }
    }
    if busy {
        return None;
    }
    if let Some(di) = vyra_core::desktop::intent(text) {
        if let Some(reply) = vyra_core::desktop::run(di) {
            return Some(reply);
        }
    }
    vyra_core::launch::quick(text)
}

/// Ajan şu an bir işin ortasında mı.
pub fn is_busy(app: &tauri::AppHandle) -> bool {
    app.state::<App>().turn.lock_safe().running
}

/// `is_busy` uygulama tutamağı olmadan (ses iş parçacığı için).
pub fn is_busy_now() -> bool {
    APP.get().is_some_and(is_busy)
}

static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

/// Bağlı monitörler listesi (Linux'ta kscreen-doctor, yedek olarak Tauri).
pub(crate) fn query_monitors(app: &tauri::AppHandle) -> Vec<vyra_core::body::Monitor> {
    #[cfg(target_os = "linux")]
    if let Ok(ms) = vyra_body::linux::list_monitors() {
        return ms;
    }
    let primary = app
        .primary_monitor()
        .ok()
        .flatten()
        .and_then(|m| m.name().cloned());
    app.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m
                .name()
                .cloned()
                .unwrap_or_else(|| format!("Ekran {}", i + 1));
            let is_primary =
                primary.as_deref() == Some(name.as_str()) || (primary.is_none() && i == 0);
            vyra_core::body::Monitor {
                name,
                x: m.position().x,
                y: m.position().y,
                width: m.size().width as i32,
                height: m.size().height as i32,
                primary: is_primary,
            }
        })
        .collect()
}

#[tauri::command]
fn list_monitors(app: tauri::AppHandle) -> Vec<vyra_core::body::Monitor> {
    query_monitors(&app)
}

/// Üst panelin ekranını seçer (`None`/`"auto"` = odaktaki ekranı izle, `"primary"` = ana ekran, `"DP-2"` = sabit monitör).
/// Ajanın ekran görüşünü kısıtlamaz (o `vision_scope` ile ayrı seçilir). Anında uygulanır.
#[tauri::command]
fn set_monitor(monitor: Option<String>, app: tauri::AppHandle) -> Result<(), String> {
    let norm = monitor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "auto" && *s != "all")
        .map(str::to_string);
    let mut s = Settings::load();
    s.monitor = norm.clone();
    s.save()?;
    let active_key = norm.as_deref().unwrap_or("auto");
    let _ = app.emit("monitor-changed", active_key);
    kwin::reload();
    place_pill(&app);
    Ok(())
}

/// Ajanın ekran görüş kapsamını seçer (`"all"`, `"active"`, `"pill"`). Anında uygulanır.
#[tauri::command]
fn set_vision_scope(scope: String, app: tauri::AppHandle) -> Result<(), String> {
    let norm = match scope.trim() {
        "active" => "active",
        "pill" => "pill",
        _ => "all",
    };
    let mut s = Settings::load();
    s.vision_scope = norm.into();
    s.save()?;
    let _ = app.emit("vision-changed", norm);
    Ok(())
}

fn place_pill(app: &tauri::AppHandle) {
    let Some(w) = app.get_webview_window("pill") else {
        return;
    };
    let s = Settings::load();
    let mode = s.monitor_mode();
    let primary_name: Option<String> = {
        #[cfg(target_os = "linux")]
        {
            vyra_body::linux::list_monitors()
                .ok()
                .and_then(|ms| ms.into_iter().find(|m| m.primary).map(|m| m.name))
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    };
    let target_mon = if mode == "primary" {
        primary_name
            .as_deref()
            .and_then(|pname| {
                app.available_monitors().ok().and_then(|ms| {
                    ms.into_iter()
                        .find(|m| m.name().is_some_and(|n| n.eq_ignore_ascii_case(pname)))
                })
            })
            .or_else(|| app.primary_monitor().ok().flatten())
            .or_else(|| w.current_monitor().ok().flatten())
    } else if mode != "auto" {
        app.available_monitors()
            .ok()
            .and_then(|ms| {
                ms.into_iter()
                    .find(|m| m.name().is_some_and(|n| n.eq_ignore_ascii_case(mode)))
            })
            .or_else(|| w.current_monitor().ok().flatten())
    } else {
        w.current_monitor().ok().flatten()
    };
    if let Some(m) = target_mon {
        if let Ok(sz) = w.outer_size() {
            let x = m.position().x + (m.size().width as i32 - sz.width as i32) / 2;
            let y = m.position().y; // dinamik ada: üst kenara yapışık
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = w.show();
    let _ = w.set_always_on_top(true); // başka uygulama öne gelince arkada kalmasın
                                       // Gösterilince GTK yüzeyi yeniden yaratılır: cam bulanıklığı her seferinde yeniden bağlanır.
    #[cfg(target_os = "linux")]
    {
        let a = app.clone();
        std::thread::spawn(move || {
            for _ in 0..25 {
                std::thread::sleep(std::time::Duration::from_millis(40));
                let (tx, rx) = std::sync::mpsc::channel();
                let b = a.clone();
                let _ = a.run_on_main_thread(move || {
                    let r = b.get_webview_window("pill").and_then(|w| blur::attach(&w));
                    let _ = tx.send(r);
                });
                if let Ok(Some(ok)) = rx.recv() {
                    let _ = a.emit("pill-glass", ok);
                    return;
                }
            }
            let _ = a.emit("pill-glass", false);
        });
    }
}

/// Panelin pencere içindeki biçimi değişti (animasyon karesi): cam bulanıklığı aynı biçimi izler.
#[tauri::command]
fn pill_shape(app: tauri::AppHandle, x: f64, y: f64, w: f64, h: f64, r: f64) {
    #[cfg(target_os = "linux")]
    {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(win) = a.get_webview_window("pill") {
                let g = (
                    x.round() as i32,
                    y.round() as i32,
                    w.round() as i32,
                    h.round() as i32,
                    r.round() as i32,
                );
                blur::shape(&win, g.0, g.1, g.2, g.3, g.4);
                input_region::set(&win, g.0, g.1, g.2, g.3, g.4);
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (app, x, y, w, h, r);
}

/// Genel kısayolla (Ctrl+Space) açılış: panel gelir, yazı alanı hazır olur.
pub fn show_pill(app: &tauri::AppHandle) {
    voice::engage_notify(app, std::time::Duration::from_secs(15));
    if let Some(w) = app.get_webview_window("pill") {
        place_pill(app);
        let _ = w.set_focus();
        let _ = app.emit("pill-focus", ());
    }
}

/// Seçilen istemciyi başlatır, Vyra MCP'sini oturuma verir, paneli açar. Önceki bağlantının yerine geçer.
#[tauri::command]
async fn connect(
    client_id: String,
    app: tauri::AppHandle,
    st: State<'_, App>,
) -> Result<(), String> {
    let c = clients::KNOWN
        .iter()
        .find(|c| c.id == client_id)
        .ok_or("bilinmeyen istemci")?;
    let s = Settings::load();
    let work = wizard::workspace()?;
    let wd = work.display().to_string();
    let mcp = wizard::mcp_server()?;
    let control = s.active_control_model();
    let (agent, mut rx) = if c.delivery == Delivery::Stream {
        // Yalnız Vyra'yı tanımlayan yapılandırma, kendi klasöründe: global Claude ayarına dokunulmaz.
        let cfg = json!({"mcpServers": {"vyra": {"command": mcp.command, "args": mcp.args}}});
        let cfg_path = work.join(".mcp.json");
        std::fs::write(
            &cfg_path,
            serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let model = control.unwrap_or_else(|| "haiku".into());
        let (cs, rx) = claude::ClaudeStream::start(
            &wd,
            &cfg_path.display().to_string(),
            &model,
            &system_prompt(&s),
        )
        .await
        .map_err(|e| e.to_string())?;
        *st.preamble.lock_safe() = None;
        (Agent::Claude(cs), rx)
    } else {
        let (b, rx) = Bridge::start(c.acp, &wd, &mcp)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(m) = control.filter(|m| b.models.iter().any(|x| &x.id == m)) {
            let _ = b.set_model(&m).await;
        }
        *st.preamble.lock_safe() = Some(system_prompt(&s));
        (Agent::Acp(b), rx)
    };
    *st.agent.lock_safe() = Some(Arc::new(agent));
    st.session_turns
        .store(0, std::sync::atomic::Ordering::Relaxed);
    *st.last_turn.lock_safe() = None;
    st.elevated_model
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let a = app.clone();
    // ACP metni parça parça (delta) gelir, Claude'da her blok tamdır. Araç çağrısı yeni bir yanıt başlatır.
    let chunks = c.delivery != Delivery::Stream;
    let last = Arc::new(Mutex::new(String::new()));
    *LAST_TEXT.lock_safe() = last.clone();
    tauri::async_runtime::spawn(async move {
        let mut fresh = true;
        while let Some(u) = rx.recv().await {
            let (label, text) = match u {
                Update::Thinking => ("Düşünüyor", None),
                Update::Tool(t) => {
                    fresh = true;
                    if std::env::var_os("VYRA_LOG").is_some() {
                        eprintln!("[vyra] araç: {t}");
                    }
                    (tool_label(&t), None)
                }
                Update::Text(t) => {
                    let mut l = last.lock_safe();
                    add_text(&mut l, t, chunks && !fresh);
                    fresh = false;
                    // Devam penceresinde Discord sohbeti eleniyorsa paneli hiç oynatma.
                    if l.trim().starts_with("__IGNORE") {
                        continue;
                    }
                    ("Yanıtlıyor", Some(l.clone()))
                }
            };
            #[cfg(debug_assertions)]
            eprintln!("[vyra] durum: {label}");
            let _ = a.emit("pill-state", json!({"state": "working", "label": label}));
            if let Some(t) = text {
                let _ = a.emit("agent-text", json!({"text": t}));
            }
        }
    });
    place_pill(&app);
    Ok(())
}

/// Yanıt metnine parça ekler (ACP deltası) ya da yerine koyar (Claude bloğu, araçtan sonraki ilk parça).
fn add_text(buf: &mut String, t: String, append: bool) {
    if append {
        buf.push_str(&t);
    } else {
        *buf = t;
    }
}

static LAST_TEXT: std::sync::LazyLock<Mutex<Arc<Mutex<String>>>> =
    std::sync::LazyLock::new(|| Mutex::new(Arc::new(Mutex::new(String::new()))));

/// İş bitince açılacak devam dinleme penceresi süresi (Ayarlar `followup_secs`, varsayılan 10 sn).
/// Kesin sınırdır; soru işareti yüzünden kendiliğinden 15 sn'ye uzatılıp sonsuz döngüye girmez.
fn followup_duration() -> std::time::Duration {
    std::time::Duration::from_secs(Settings::load().followup_secs as u64)
}

/// Metni ajana iter ve durumu panele bildirir (yazı için doğrudan).
pub async fn dispatch(text: String, app: tauri::AppHandle, st: &App) -> Result<(), String> {
    dispatch_voice(text, false, app, st).await
}

/// Sesli yoldan gelen metni iter. `uncertain`: devam penceresinde isim söylenmeden (veya 3. tekil) geldi;
/// ajan bunun Discord/oda sohbeti olduğunu anlarsa `__IGNORE__` döner ve pencere sessizce kapanır.
pub async fn dispatch_voice(
    text: String,
    uncertain: bool,
    app: tauri::AppHandle,
    st: &App,
) -> Result<(), String> {
    dispatch_core(text, uncertain, None, None, app, st).await
}

/// Ortak görev yönlendirici (ses, panel ve harici kontrol RPC'si).
/// `external_source`: `Some("antigravity" | "claude" | ...)` ise harici RPC çağrısıdır — panel görünür olur,
/// görev sonunda mikrofon devam penceresi açılmaz ve `waiter` varsa sonuç ona iletilir.
async fn dispatch_core(
    text: String,
    uncertain: bool,
    external_source: Option<String>,
    waiter: Option<std::sync::mpsc::Sender<TurnOutcome>>,
    app: tauri::AppHandle,
    st: &App,
) -> Result<(), String> {
    let is_external = external_source.is_some();
    let hist_label = |q: &str| match external_source.as_deref().map(str::trim) {
        Some(src) if !src.is_empty() => format!("[{src}] {q}"),
        _ => q.to_string(),
    };
    if is_external {
        if vyra_core::confirm::pending().is_some() {
            return Err(vyra_core::confirm::INPUT_BLOCKED.into());
        }
        let a = app.clone();
        let _ = app.run_on_main_thread(move || place_pill(&a));
    }
    // Oturum hafızası sıfırlama ("yeni sohbet", "hafızayı sıfırla"): taze ajan oturumu başlatır.
    if matches!(
        vyra_core::desktop::intent(&text),
        Some(vyra_core::desktop::DesktopIntent::ResetSession)
    ) {
        reset_session(app.clone(), app.state::<App>()).await?;
        let reply = "Yeni oturum başlattım.".to_string();
        vyra_core::history::add(&hist_label(&text), &reply, "local");
        let _ = app.emit("history-changed", ());
        if !is_external {
            voice::engage_notify(&app, followup_duration());
        }
        let _ = app.emit("pill-state", json!({"state": "idle", "label": reply}));
        if let Some(tx) = waiter {
            let _ = tx.send(TurnOutcome {
                ok: true,
                status: "ok".into(),
                via: "local".into(),
                reply,
            });
        }
        return Ok(());
    }
    // Hızlı yol: ajan boşsa "Durdur" gibi medya komutları da yerelde çalışır; iş sürerken yalnız kesme değilse yerelde dene.
    let busy = st.turn.lock_safe().running;
    if !busy || interrupt(&text).is_none() {
        let t = text.clone();
        let allow_followup = !uncertain || voice::is_engaged();
        if let Ok(Some(reply)) =
            tauri::async_runtime::spawn_blocking(move || local(&t, busy, allow_followup)).await
        {
            vyra_core::history::add(&hist_label(&text), &reply, "local");
            let _ = app.emit("history-changed", ());
            st.notes.lock_safe().push(format!("\"{text}\" → {reply}"));
            if !is_external {
                voice::engage_notify(&app, followup_duration());
            }
            let state = if busy { "working" } else { "idle" };
            let _ = app.emit("pill-state", json!({"state": state, "label": reply}));
            if let Some(tx) = waiter {
                let _ = tx.send(TurnOutcome {
                    ok: true,
                    status: "ok".into(),
                    via: "local".into(),
                    reply,
                });
            }
            return Ok(());
        }
    }
    // Ajan kapalıysa, çöktüyse ya da eski ekran görüntüleriyle şişmiş/uzun süre boşta kalmışsa taze oturum aç.
    // (Kalıcı hafıza ve bilgisayar profili otomatik yüklenir; eski screenshot jetonları limit yakmaz!)
    let cur_turns = st.session_turns.load(std::sync::atomic::Ordering::Relaxed);
    let stale_idle = st
        .last_turn
        .lock_safe()
        .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(15 * 60));
    let should_rotate =
        !busy && !uncertain && !voice::is_engaged() && (cur_turns >= 14 || stale_idle);
    let need_reconnect = should_rotate || st.agent.lock_safe().as_ref().is_none_or(|a| !a.alive());
    if need_reconnect {
        if let Some(cid) = Settings::load().client {
            let lbl = if should_rotate {
                "Taze oturum açılıyor"
            } else {
                "Yeniden bağlanıyor"
            };
            let _ = app.emit("pill-state", json!({"state": "working", "label": lbl}));
            connect(cid, app.clone(), app.state::<App>()).await?;
        }
    }
    let agent = st.agent.lock_safe().clone().ok_or(
        "Vyra uygulamasında seçili yapay zekâ yok; doğrudan vyra MCP masaüstü araçlarını kullanabilirsin.",
    )?;
    // Otomatik kipte akıllı yönlendirme: kullanıcı hatayı düzeltiyorsa VEYA karmaşık çok adımlı görev veriyorsa
    // YALNIZ bu turda orta kademeye (ör. Sonnet) çıkıp kusursuz çöz, sonraki basit komutta hemen hafif kademeye (Haiku) dön.
    {
        let s = Settings::load();
        if s.routing != "manual" {
            let light = s.active_control_model();
            let medium =
                s.tiers.medium.clone().or_else(|| {
                    (s.client.as_deref() == Some("claude")).then(|| "sonnet".to_string())
                });
            let turns_now = st.session_turns.load(std::sync::atomic::Ordering::Relaxed);
            let want_medium =
                (turns_now > 0 && is_correction_signal(&text)) || is_complex_task(&text);
            if want_medium {
                if let Some(ref m) = medium {
                    if light.as_deref() != Some(m.as_str()) {
                        let _ = agent.set_model(m).await;
                        st.elevated_model
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            } else if st
                .elevated_model
                .swap(false, std::sync::atomic::Ordering::Relaxed)
            {
                if let Some(ref l) = light {
                    let _ = agent.set_model(l).await;
                }
            }
        }
    }
    let turn = st.turn.clone();
    {
        let mut t = turn.lock_safe();
        if t.running {
            let cut = interrupt(&text);
            if cut.is_some() {
                agent.cancel();
            }
            let add = match cut {
                Some(rest) if rest.is_empty() => String::new(),
                Some(_) => format!("(Önceki işi durdurdum.) {text}"),
                None => text,
            };
            if !add.is_empty() {
                t.queue.push(add);
                if let Some(tx) = waiter {
                    t.waiters.push(tx);
                }
                let _ = app.emit(
                    "pill-state",
                    json!({"state": "working", "label": "Ekini aldım"}),
                );
            } else if let Some(tx) = waiter {
                let _ = tx.send(TurnOutcome {
                    ok: true,
                    status: "stopped".into(),
                    via: "stopped".into(),
                    reply: "Durduruldu".into(),
                });
            }
            return Ok(());
        }
        if interrupt(&text).is_some_and(|r| r.is_empty()) {
            if let Some(tx) = waiter {
                let _ = tx.send(TurnOutcome {
                    ok: true,
                    status: "stopped".into(),
                    via: "stopped".into(),
                    reply: "Durduruldu".into(),
                });
            }
            return Ok(());
        }
        t.running = true;
        if let Some(tx) = waiter {
            t.waiters.push(tx);
        }
    }
    let mut asked = text.clone();
    let notes = std::mem::take(&mut *st.notes.lock_safe());
    let ctx = context_header();
    let guard = if uncertain { "[Devam]\n" } else { "" };
    let text = if notes.is_empty() {
        format!("{ctx}\n{guard}{text}")
    } else {
        format!(
            "{ctx}\n{guard}[Vyra already did: {}]\n{text}",
            notes.join("; ")
        )
    };
    let text = match st.preamble.lock_safe().take() {
        Some(p) => format!("[Oturum talimatı] {p}\n\n[Kullanıcı] {text}"),
        None => text,
    };
    let last = LAST_TEXT.lock_safe().clone();
    // Belirsiz devam sözünde paneli "Düşünüyor" ile zıplatma; yalnız kesin komut/soruda göster.
    if !uncertain {
        let _ = app.emit(
            "pill-state",
            json!({"state": "working", "label": "Düşünüyor"}),
        );
    }
    let e0 = epoch(&app);
    tauri::async_runtime::spawn(async move {
        let mut text = text;
        let mut cur_uncertain = uncertain;
        loop {
            last.lock_safe().clear();
            let turn_t0 = std::time::Instant::now();
            let r = agent.prompt(&text).await;
            vyra_core::perf::record("turn", turn_t0.elapsed().as_millis() as u64, None);
            let reply = last.lock_safe().trim().to_string();
            let (next, waiters) = {
                let mut t = turn.lock_safe();
                if r.is_err() {
                    t.queue.clear();
                }
                if t.queue.is_empty() {
                    t.running = false;
                    (None, std::mem::take(&mut t.waiters))
                } else {
                    (Some(std::mem::take(&mut t.queue).join("\n")), Vec::new())
                }
            };
            if let Some(n) = next {
                // İş sürerken kullanıcı ek talimat verdiyse karmaşıklık/düzeltme denetimiyle kesintisiz devam et.
                {
                    let s = Settings::load();
                    if s.routing != "manual" && (is_correction_signal(&n) || is_complex_task(&n)) {
                        let medium = s.tiers.medium.clone().or_else(|| {
                            (s.client.as_deref() == Some("claude")).then(|| "sonnet".to_string())
                        });
                        if let Some(ref m) = medium {
                            let _ = agent.set_model(m).await;
                            app.state::<App>()
                                .elevated_model
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
                asked = format!("{asked}\n{n}");
                text = format!(
                    "{}\n[User added while you were working — keep what you just did and complete this too:]\n{n}",
                    context_header()
                );
                cur_uncertain = false;
                let _ = app.emit(
                    "pill-state",
                    json!({"state": "working", "label": "Devam ediyor"}),
                );
                continue;
            }
            let stopped = epoch(&app) != e0;
            // Ajan bunun sohbet/gürültü olduğunu anladı (__IGNORE__) ya da devam penceresinde anlamsız
            // söz için "anlayamadım / teşekkürler" döndü: sessizce geç, geçmişe yazma, süreyi UZATMA!
            let ignored = !stopped
                && cur_uncertain
                && r.is_ok()
                && (reply == "__IGNORE__"
                    || reply.contains("__IGNORE__")
                    || is_uncertain_confusion(&reply));
            if ignored {
                if std::env::var_os("VYRA_LOG").is_some() {
                    eprintln!(
                        "[vyra] devam penceresinde sohbet/gürültü elendi: {asked:?} → {reply:?}"
                    );
                }
                for tx in waiters {
                    let _ = tx.send(TurnOutcome {
                        ok: true,
                        status: "ignored".into(),
                        via: "agent".into(),
                        reply: String::new(),
                    });
                }
                let _ = app.emit("pill-ignore", ());
                break;
            }
            // Gerçek bir iş/yanıt tamamlandı: sesli görevde devam penceresi aç, harici görevde mikrofonu tetikleme.
            if !stopped && r.is_ok() {
                let st_done = app.state::<App>();
                st_done
                    .session_turns
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                *st_done.last_turn.lock_safe() = Some(std::time::Instant::now());
                if !is_external {
                    voice::engage_notify(&app, followup_duration());
                }
            } else if !is_external {
                voice::disengage(&app);
            }
            let ev = match r {
                _ if stopped => json!({"state": "idle", "label": "Durduruldu"}),
                Ok(r) if r == "cancelled" => json!({"state": "idle", "label": "Durduruldu"}),
                Ok(_) => json!({"state": "idle", "label": reply}),
                Err(e) => json!({"state": "error", "label": e.to_string()}),
            };
            let (via, a) = match ev["state"].as_str() {
                Some("error") => ("error", ev["label"].as_str().unwrap_or_default()),
                _ if ev["label"] == "Durduruldu" => ("stopped", reply.as_str()),
                _ => ("agent", reply.as_str()),
            };
            let hist_q = match external_source.as_deref().map(str::trim) {
                Some(src) if !src.is_empty() => format!("[{src}] {asked}"),
                _ => asked.clone(),
            };
            vyra_core::history::add(&hist_q, a, via);
            let _ = app.emit("history-changed", ());
            vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Done);
            let outcome = TurnOutcome {
                ok: via != "error",
                status: match via {
                    "error" => "error",
                    "stopped" => "stopped",
                    _ => "ok",
                }
                .into(),
                via: via.into(),
                reply: a.to_string(),
            };
            for tx in waiters {
                let _ = tx.send(outcome.clone());
            }
            #[cfg(debug_assertions)]
            eprintln!("[vyra] tur bitti: {ev}");
            let _ = app.emit("pill-state", ev);
            break;
        }
    });
    Ok(())
}

/// Harici AI istemcilerinden (Antigravity, Claude Code, Gemini CLI, opencode, betikler...)
/// yerel jetonlu kontrol kapısına gelen istekleri yürütür.
fn handle_control_cmd(
    app: &tauri::AppHandle,
    cmd: vyra_core::control::Command,
) -> vyra_core::control::Response {
    use vyra_core::control::{Command, Response};
    match cmd {
        Command::Status => {
            let s = Settings::load();
            let busy = is_busy(app);
            Response {
                ok: true,
                status: if busy { "working" } else { "idle" }.into(),
                reply: if busy {
                    "Vyra şu an bir görev yürütüyor."
                } else {
                    "Vyra hazır."
                }
                .into(),
                via: None,
                client: s.client,
                busy: Some(busy),
                pid: Some(std::process::id()),
                version: Some(env!("CARGO_PKG_VERSION").into()),
            }
        }
        Command::Stop => {
            stop_all(app);
            Response::ok("stopped", "Vyra durduruldu.")
        }
        Command::Dispatch {
            text,
            source,
            wait,
            timeout_secs,
        } => {
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                return Response::err("bad_request", "Boş görev gönderilemez.");
            }
            if vyra_core::confirm::pending().is_some() {
                return Response::err("blocked", vyra_core::confirm::INPUT_BLOCKED);
            }
            let src = source
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("external")
                .to_string();
            let (tx, rx) = if wait {
                let (tx, rx) = std::sync::mpsc::channel();
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
            let app_c = app.clone();
            let dispatched = tauri::async_runtime::block_on(async move {
                let st = app_c.state::<App>();
                dispatch_core(trimmed, false, Some(src), tx, app_c.clone(), st.inner()).await
            });
            if let Err(e) = dispatched {
                return Response::err("error", e);
            }
            let Some(rx) = rx else {
                return Response {
                    ok: true,
                    status: "queued".into(),
                    reply: "Görev Vyra'ya iletildi.".into(),
                    via: None,
                    client: Settings::load().client,
                    busy: Some(is_busy(app)),
                    pid: Some(std::process::id()),
                    version: None,
                };
            };
            let limit = std::time::Duration::from_secs(timeout_secs.unwrap_or(180).clamp(5, 600));
            match rx.recv_timeout(limit) {
                Ok(out) => Response {
                    ok: out.ok,
                    status: out.status,
                    reply: out.reply,
                    via: Some(out.via),
                    client: Settings::load().client,
                    busy: Some(is_busy(app)),
                    pid: Some(std::process::id()),
                    version: None,
                },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Response::err(
                    "timeout",
                    "Görev zaman aşımına uğradı; Vyra arka planda sürüyor olabilir (durdurmak için vyra_stop kullan).",
                ),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    Response::err("error", "Görev beklenmedik şekilde sonlandı.")
                }
            }
        }
    }
}

/// Panelden yazılan metni ajana iter.
#[tauri::command]
async fn send_text(text: String, app: tauri::AppHandle, st: State<'_, App>) -> Result<(), String> {
    dispatch(text, app, st.inner()).await
}

/// Ajan oturumunu temiz bağlamla yeniden başlatır (Skydive'daki "Reset memory" karşılığı).
#[tauri::command]
async fn reset_session(app: tauri::AppHandle, st: State<'_, App>) -> Result<(), String> {
    stop_all(&app);
    st.notes.lock_safe().clear();
    let cid = Settings::load().client.ok_or("seçili yapay zekâ yok")?;
    connect(cid, app, st).await
}

/// Durdur (düğme, Esc Esc): ajanın işi, bekleyen sözler ve yazıya çevrilmekte olan konuşma birlikte durur.
/// Panel ajanın onayını beklemeden hemen "Durduruldu" der.
#[tauri::command]
fn stop(app: tauri::AppHandle) {
    stop_all(&app);
}

pub fn stop_all(app: &tauri::AppHandle) {
    stop_all_with_label(app, "Durduruldu");
}

pub fn stop_all_with_label(app: &tauri::AppHandle, label: &str) {
    let st = app.state::<App>();
    st.epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    st.turn.lock_safe().queue.clear();
    if let Some(a) = st.agent.lock_safe().as_ref() {
        a.cancel();
    }
    vyra_core::cursor_fx::emit(&vyra_core::cursor_fx::FxEvent::Done);
    // Çalışmakta olan MCP eylemleri (yazma, sürükleme) de dursun: dosya tabanlı damga süreçler arası görünür.
    vyra_core::cursor_fx::trigger_yield();
    let _ = app.emit("pill-state", json!({"state": "idle", "label": label}));
}

/// Tema vurgu rengini değiştirir ve tüm açık pencerelere anında yayınlar.
#[tauri::command]
fn set_accent(accent: String, app: tauri::AppHandle) -> Result<(), String> {
    let norm = match accent.trim() {
        "cobalt" | "indigo" => "cobalt",
        "violet" => "violet",
        "teal" | "cyan" | "emerald" => "teal",
        "rose" => "rose",
        "amber" => "amber",
        _ => "mono",
    };
    let mut s = Settings::load();
    s.accent = norm.into();
    s.save()?;
    let _ = app.emit("accent-changed", norm);
    #[cfg(target_os = "linux")]
    {
        let norm_s = norm.to_string();
        let _ = app.run_on_main_thread(move || overlay_linux::set_accent(norm_s));
    }
    Ok(())
}

/// Açık/koyu arayüz temasını değiştirir ve tüm pencerelere anında yayınlar.
#[tauri::command]
fn set_theme(theme: String, app: tauri::AppHandle) -> Result<(), String> {
    let norm = if theme.trim().eq_ignore_ascii_case("light") {
        "light"
    } else {
        "dark"
    };
    let mut s = Settings::load();
    s.theme = norm.into();
    s.save()?;
    let _ = app.emit("theme-changed", norm);
    #[cfg(target_os = "linux")]
    {
        let is_light = norm == "light";
        let _ = app.run_on_main_thread(move || overlay_linux::set_light(is_light));
    }
    Ok(())
}

/// Arayüz dilini (`en` / `tr`) değiştirir ve tüm pencerelere anında yayınlar.
#[tauri::command]
fn set_ui_lang(ui_lang: String, app: tauri::AppHandle) -> Result<(), String> {
    let norm = if ui_lang.trim().eq_ignore_ascii_case("tr") {
        "tr"
    } else {
        "en"
    };
    let mut s = Settings::load();
    s.ui_lang = norm.into();
    s.save()?;
    let _ = app.emit("ui-lang-changed", norm);
    Ok(())
}

/// Sistem başlangıcında otomatik başlatmayı açar veya kapatır (Linux systemd/XDG, macOS LaunchAgent, Windows HKCU Run).
#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    vyra_core::autostart::set_enabled(enabled)?;
    let mut s = Settings::load();
    s.autostart = enabled;
    s.save()?;
    Ok(enabled)
}

#[tauri::command]
fn get_autostart() -> bool {
    vyra_core::autostart::is_enabled()
}

/// Ayarlar penceresi (kurulumdan sonra): işletim sisteminin kendi çerçevesi, büyütme kapalı. İlk kurulum
/// sihirbazı bir daha görünmez. `pane`: açılacak bölüm ("ai", "voice", "history"...).
fn open_settings_pane(app: &tauri::AppHandle, pane: &str) {
    let w = match app.get_webview_window("settings") {
        Some(w) => {
            let _ = app.emit_to("settings", "settings-pane", pane);
            w
        }
        None => match tauri::WebviewWindowBuilder::new(
            app,
            "settings",
            tauri::WebviewUrl::App(format!("settings.html#{pane}").into()),
        )
        .title("Vyra Ayarları")
        .inner_size(900.0, 640.0)
        .min_inner_size(900.0, 640.0)
        .max_inner_size(900.0, 640.0)
        .resizable(false)
        .maximizable(false)
        .center()
        .build()
        {
            Ok(w) => w,
            Err(e) => return eprintln!("ayarlar penceresi: {e}"),
        },
    };
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}

/// Paneldeki dişli düğmesi ve tepsi: kurulum bittiyse Ayarlar, bitmediyse sihirbaz.
#[tauri::command]
fn open_settings(app: tauri::AppHandle) {
    if Settings::load().onboarded {
        return open_settings_pane(&app, "ai");
    }
    if let Some(w) = app.get_webview_window("wizard") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// "Mikrofon hep açık"ı açar/kapatır (Ayarlar). Açılınca dinleme başlar, kapanınca mikrofon anında durur.
#[tauri::command]
fn set_always_listen(on: bool, app: tauri::AppHandle) -> Result<(), String> {
    let mut s = Settings::load();
    s.always_listen = on;
    s.save()?;
    voice::invalidate_cache();
    let _ = app.emit("always-listen", on);
    if on {
        voice::voice_start(app.state::<App>(), app.clone())?;
    } else {
        voice::voice_stop(app.state::<App>(), app.clone());
    }
    Ok(())
}

#[tauri::command]
fn languages() -> Vec<(&'static str, &'static str, &'static str)> {
    vyra_core::langs::ALL
        .iter()
        .map(|l| (l.code, l.native, l.english))
        .collect()
}

/// Geçmişteki bir soruyu yeniden sorar.
#[tauri::command]
async fn history_ask(
    text: String,
    app: tauri::AppHandle,
    st: State<'_, App>,
) -> Result<(), String> {
    place_pill(&app);
    dispatch(text, app, st.inner()).await
}

/// Panelin penceresini içeriğe göre boyutlandırır (uzun yanıt sığsın, kısayken boşuna yer kaplamasın).
#[tauri::command]
fn fit_pill(app: tauri::AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window("pill") {
        // GTK küçük pencereyi yalnız en küçük ve en büyük boyut aynı verilince tutar; ikisi de hedef boyut.
        let size = tauri::LogicalSize::new(460.0, height.clamp(58.0, 340.0));
        let _ = w.set_min_size(Some(size));
        let _ = w.set_max_size(Some(size));
        let _ = w.set_size(size);
    }
}

/// İmleç gerçekten panelin görünen şeklinin üstünde mi? WebKit, panelden çıkıldığında `pointerleave`'i her zaman
/// göndermiyor (panel "üstünde" sanılıp açık kalıyordu); KWin'in bildirdiği gerçek konuma bakılır.
/// Bilinmiyorsa (KDE dışı, konum yok) `None`: arayüz kendi olaylarına güvenir.
#[tauri::command]
fn pointer_over_pill() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        let (cx, cy) = vyra_core::cursor_fx::read_cursor_pos()?;
        let win = vyra_core::focus::read_windows()
            .into_iter()
            .find(|w| w.class == "vyra-app" && w.w < 600)?;
        Some(input_region::contains(
            f64::from(cx - win.x),
            f64::from(cy - win.y),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    None
}

#[tauri::command]
fn hide_pill(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("pill") {
        #[cfg(target_os = "linux")]
        crate::blur::detach();
        let _ = w.hide();
    }
}

/// Kod görevleri için klasör seçtirir ve projeyi ekler (ad = klasör adı).
#[tauri::command]
async fn add_project(
    app: tauri::AppHandle,
) -> Result<Option<vyra_core::settings::Project>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(|e| e.to_string())?;
    let Some(p) = picked else { return Ok(None) };
    let path = p.into_path().map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let proj = vyra_core::settings::Project {
        name,
        path: path.display().to_string(),
    };
    let mut s = Settings::load();
    if !s.projects.iter().any(|x| x.path == proj.path) {
        s.projects.push(proj.clone());
        s.save()?;
    }
    Ok(Some(proj))
}

/// Geliştirme: `VYRA_STEP=2` ile sihirbazı belirli adımda aç (ekran görüntüsü testleri için).
#[tauri::command]
fn dev_step() -> Option<u32> {
    std::env::var("VYRA_STEP").ok().and_then(|s| s.parse().ok())
}

/// Sihirbaz bitti: ayarı kaydet, sihirbazı gizle. (Bağlantı `connect` ile ayrıca yapılır.)
#[tauri::command]
fn finish_setup(app: tauri::AppHandle) -> Result<(), String> {
    let mut s = Settings::load();
    s.onboarded = true;
    s.save()?;
    if let Some(w) = app.get_webview_window("wizard") {
        let _ = w.hide();
    }
    Ok(())
}

/// Sistem tepsisi: sade menü — yalnız Ayarlar ve Vyra'dan çık (kullanıcı tercihi).
fn tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    let settings = MenuItem::with_id(app, "settings", "Ayarlar", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Vyra'dan çık", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &quit])?;
    let mut b = tauri::tray::TrayIconBuilder::with_id("vyra")
        .tooltip("Vyra")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "settings" => open_settings(app.clone()),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(i) = app.default_window_icon() {
        b = b.icon(i.clone());
    }
    b.build(app)?;
    Ok(())
}

fn main() {
    vyra_core::ipc::secure_data_dir();
    tauri::Builder::default()
        // Pencere kapatılınca uygulama kapanmaz, gizlenir: tepsiden geri açılır.
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
            // Pill yeniden boyutlanınca GTK girdi bölgesini sıfırlar: şekil kısa bir gecikmeyle geri yüklenir.
            #[cfg(target_os = "linux")]
            if w.label() == "pill" && matches!(e, tauri::WindowEvent::Resized(_)) {
                let app = w.app_handle().clone();
                std::thread::spawn(move || {
                    for ms in [30u64, 150] {
                        std::thread::sleep(std::time::Duration::from_millis(ms));
                        let a = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            if let Some(win) = a.get_webview_window("pill") {
                                input_region::reapply(&win);
                            }
                        });
                    }
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Aramadan ikinci kez açılırsa: kurulum bittiyse paneli getir, değilse sihirbazı öne al.
            if Settings::load().onboarded {
                place_pill(app);
            } else if let Some(w) = app.get_webview_window("wizard") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .manage(App::default())
        .setup(|app| {
            let _ = APP.set(app.handle().clone());
            // Geliştirme kancası: arayüze dokunmadan bağlan ve metin gönder (testler için).
            if let Ok(id) = std::env::var("VYRA_AUTOCONNECT") {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<App>();
                    if let Err(e) = connect(id, h.clone(), st).await {
                        eprintln!("autoconnect: {e}");
                        return;
                    }
                    if let Ok(t) = std::env::var("VYRA_AUTOSEND") {
                        tokio_sleep().await;
                        let st = h.state::<App>();
                        let _ = send_text(t, h.clone(), st).await;
                    }
                });
            }
            tray(app)?;
            {
                let h = app.handle().clone();
                if let Err(e) = vyra_core::control::start_server(move |cmd| handle_control_cmd(&h, cmd)) {
                    eprintln!("[vyra] yerel kontrol kapısı açılamadı: {e}");
                }
            }
            {
                let h = app.handle().clone();
                vyra_core::cursor_fx::start_receiver(move |ev| overlay_ctl::handle_cursor_fx(&h, ev));
            }
            {
                // Tüm işletim sistemlerinde (Linux evdev / macOS CGEventTap / Windows WH_MOUSE_LL)
                // Vyra imleci gerçekten yönetirken kullanıcı fiziksel fareye dokunduğu an durdurup kontrolü geri verir.
                let h = app.handle().clone();
                vyra_body::watch_user_mouse(move || {
                    confirm_card::note_physical_touch();
                    if Settings::load().cursor_fx
                        && is_busy(&h)
                        && overlay_ctl::cursor_actively_controlled()
                    {
                        vyra_core::cursor_fx::trigger_yield();
                        stop_all_with_label(&h, "Kontrol sende");
                    }
                });
            }
            // Onay kartı için fiziksel tıklama basışı (Linux). İzlenen aygıt yoksa kart onaylanamaz (güvenli taraf).
            let pressing = vyra_body::watch_user_press(confirm_card::note_physical_press);
            if cfg!(target_os = "linux") && pressing == 0 {
                eprintln!("[vyra] fiziksel fare izleyicisi başlamadı (/dev/input erişimi?): onay kartı onaylanamaz");
            }
            confirm_card::start(app.handle().clone());
            kwin::pin();
            #[cfg(target_os = "linux")]
            {
                kwin::serve(app.handle().clone());
                // Küresel Esc+Esc acil durdurma (yalnız Vyra bir iş yaparken tetiklenir; boşta oyun/editörleri bozmaz).
                let h = app.handle().clone();
                vyra_body::linux::watch_double_esc(move || {
                    if is_busy(&h) {
                        stop_all(&h);
                    }
                });
            }
            // Kurulum tamamsa sihirbazı gösterme: kayıtlı istemciye bağlan, yalnız panel açılsın.
            let s = Settings::load();
            if s.onboarded && std::env::var("VYRA_STEP").is_err() {
                if let (Some(id), Some(w)) = (s.client, app.get_webview_window("wizard")) {
                    let _ = w.hide();
                    let h = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        let st = h.state::<App>();
                        let r = connect(id, h.clone(), st).await;
                        if r.is_ok() && Settings::load().always_listen {
                            let _ = voice::voice_start(h.state::<App>(), h.clone());
                        }
                        if let Err(e) = r {
                            eprintln!("bağlanılamadı: {e}");
                            if let Some(w) = h.get_webview_window("wizard") {
                                let _ = w.show();
                            }
                        }
                    });
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            wizard::detect_clients,
            wizard::mcp_integrations,
            wizard::toggle_mcp_integration,
            wizard::install_prepare,
            wizard::install_client,
            wizard::login_client,
            wizard::open_url,
            wizard::client_models,
            connect,
            reset_session,
            send_text,
            stop,
            confirm_card::confirm_answer,
            open_settings,
            pointer_over_pill,
            hide_pill,
            fit_pill,
            pill_shape,
            add_project,
            wizard::workspace_path,
            voice::get_settings,
            voice::set_settings,
            voice::list_models,
            voice::list_mics,
            voice::aec_available,
            voice::set_echo_cancel,
            voice::download_model,
            voice::ensure_vad,
            voice::voice_start,
            voice::voice_stop,
            voice::voice_mute,
            perms::check_permissions,
            perms::fix_permission,
            dev_step,
            finish_setup,
            memory_cmds::history_list,
            memory_cmds::history_clear,
            memory_cmds::memory_get,
            memory_cmds::memory_add,
            memory_cmds::memory_add_vocab,
            memory_cmds::memory_forget,
            memory_cmds::memory_clear,
            memory_cmds::machine_summary,
            languages,
            set_always_listen,
            list_monitors,
            set_monitor,
            set_vision_scope,
            overlay_ctl::set_cursor_fx,
            set_accent,
            set_theme,
            set_ui_lang,
            set_autostart,
            get_autostart,
            overlay_ctl::overlay_hide,
            history_ask,
        ])
        .build(tauri::generate_context!())
        .expect("Vyra uygulaması başlatılamadı")
        .run(|_, e| {
            if matches!(e, tauri::RunEvent::Exit) {
                aec::disable();
                vyra_core::control::unpublish();
                kwin::unpin();
                vyra_core::focus::clear();
            }
        });
}

async fn tokio_sleep() {
    tauri::async_runtime::spawn(async {
        std::thread::sleep(std::time::Duration::from_millis(1500))
    })
    .await
    .ok();
}

#[cfg(test)]
mod tests {
    use super::{add_text, local};

    #[test]
    fn acp_parcalari_birlesir_arac_sonrasi_yeni_yanit() {
        let mut b = String::new();
        // ACP: "Discord'u " + "açtım." tek yanıt; araçtan sonra gelen ilk parça öncekinin yerine geçer.
        add_text(&mut b, "Bakıyorum".into(), false);
        add_text(&mut b, "Discord'u ".into(), false);
        add_text(&mut b, "açtım.".into(), true);
        assert_eq!(b, "Discord'u açtım.");
    }

    #[test]
    fn hizli_yol_saat_sorusunu_ajan_calisirken_de_yanitlar_ama_uygulama_acmaz() {
        let ans = local("saat kaç", true, false);
        assert!(
            ans.is_some(),
            "saat sorusu ajan meşgulken bile 0-token yanıt vermeli"
        );
        assert!(
            local("karmaşık bir ekran görevi yap", false, false).is_none(),
            "bilinmeyen görev yerel hızlı yoldan geçip ajana gitmeli"
        );
    }
}
