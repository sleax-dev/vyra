//! KDE Plasma (Wayland): istemci "hep üstte" ve üst-orta konumunu isteyemez, pencere yöneticisi ister.
//! Uygulama çalışırken KWin'e küçük bir betik yüklenir:
//! - panel başka uygulamaların arkasına düşmez ve seçili monitörün üst ortasına konur,
//! - odaktaki pencere ve açık pencere geometrileri uygulamaya bildirilir (odak koruması + Wayland AT-SPI hizalama),
//! - Ctrl+Space kısayolu paneli açar/küçültür,
//! - ajan istediğinde belirli bir pencere KWin üzerinden öne getirilir.
use std::process::{Command, Stdio};
use vyra_core::LockExt;

const NAME: &str = "vyra-pill";
const BUS: &str = "app.vyra.desktop.Pill";

// Panel = Vyra sınıfından, 600 px'ten dar pencere (sihirbaz 900 px). Wayland'da görev çubuğu bayrağı güvenilmez.
// `__TARGET_MONITOR__` çalışma zamanında seçili monitör adıyla ("auto", "all" veya "DP-2"...) değiştirilir.
const SCRIPT_TMPL: &str = r#"
const TARGET_MON = __TARGET_MONITOR__;
const PRIMARY_MON = __PRIMARY_MONITOR__;
// Vyra'nın kendi paneli yapay zekânın gördüğü ekran görüntüsünde yer almasın (DeskDive `capture_excluded`).
const EXCLUDE_CAPTURE = __EXCLUDE_CAPTURE__;
let wantFocus = 0, last = workspace.activeWindow || null;
const pills = [];
const isPill = (w) => w && w.normalWindow && w.caption === "Vyra" && String(w.resourceClass).toLowerCase().indexOf("vyra") >= 0 && w.frameGeometry.width < 600;
const isOverlay = (w) => w && w.caption === "Vyra Overlay" && String(w.resourceClass).toLowerCase().indexOf("vyra") >= 0;
function findScreenByName(name) {
  if (!name) return null;
  const screens = workspace.screens || [];
  const want = String(name).toLowerCase();
  for (let i = 0; i < screens.length; i++) {
    if (String(screens[i].name).toLowerCase() === want) return screens[i];
  }
  return null;
}
function pickOutput() {
  if (TARGET_MON === "primary") {
    const p = findScreenByName(PRIMARY_MON);
    if (p) return p;
    const screens = workspace.screens || [];
    if (screens.length > 0) return screens[0];
  } else if (TARGET_MON && TARGET_MON !== "auto" && TARGET_MON !== "all") {
    const s = findScreenByName(TARGET_MON);
    if (s) return s;
  }
  return (last && last.output) || workspace.activeScreen;
}
function retint() {
  const o = pickOutput(), og = o.geometry, a = workspace.clientArea(KWin.PlacementArea, o, workspace.currentDesktop);
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Retint", og.x, og.y, og.width, og.height, a.y - og.y);
}
function sendWindows() {
  const act = workspace.activeWindow;
  const list = [];
  const ws = workspace.windowList();
  for (let i = 0; i < ws.length; i++) {
    const w = ws[i];
    if (!w || !w.normalWindow || w.specialWindow || w.desktopWindow || w.dock || isOverlay(w)) continue;
    const fg = w.frameGeometry;
    const cg = w.clientGeometry || fg;
    list.push({
      id: String(w.internalId),
      class: String(w.resourceClass || ""),
      caption: String(w.caption || ""),
      output: w.output ? String(w.output.name) : "",
      x: Math.round(fg.x), y: Math.round(fg.y), w: Math.round(fg.width), h: Math.round(fg.height),
      cx: Math.round(cg.x), cy: Math.round(cg.y), cw: Math.round(cg.width), ch: Math.round(cg.height),
      active: !!(act && act.internalId === w.internalId),
      minimized: !!w.minimized
    });
  }
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Windows", JSON.stringify(list));
}
function sendFocus(w) {
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Focus",
    w ? String(w.internalId) : "",
    w ? String(w.resourceClass || "") : "",
    w ? String(w.caption || "") : "",
    (w && w.output) ? String(w.output.name) : "");
}
function place(p) {
  if (p.moved || p.busy) return;
  const w = p.w, o = pickOutput(), a = workspace.clientArea(KWin.PlacementArea, o, workspace.currentDesktop), g = w.frameGeometry;
  if (p.out !== o.name) { p.out = o.name; retint(); }
  const x = Math.round(a.x + (a.width - g.width) / 2), y = a.y;
  if (Math.abs(g.x - x) < 2 && Math.abs(g.y - y) < 2) return;
  p.busy = true;
  w.frameGeometry = { x: x, y: y, width: g.width, height: g.height };
  p.busy = false;
  sendWindows();
}
function trackWin(w) {
  if (!w || !w.normalWindow || isPill(w) || isOverlay(w)) return;
  if (w.frameGeometryChanged) w.frameGeometryChanged.connect(() => {
    sendWindows();
    if (workspace.activeWindow && workspace.activeWindow.internalId === w.internalId) sendFocus(w);
  });
  if (w.outputChanged) w.outputChanged.connect(() => {
    sendWindows();
    if (workspace.activeWindow && workspace.activeWindow.internalId === w.internalId) sendFocus(w);
  });
  if (w.captionChanged) w.captionChanged.connect(() => {
    sendWindows();
    if (workspace.activeWindow && workspace.activeWindow.internalId === w.internalId) sendFocus(w);
  });
  if (w.minimizedChanged) w.minimizedChanged.connect(() => sendWindows());
}
function pin(w) {
  if (isOverlay(w)) {
    w.keepAbove = true;
    w.skipTaskbar = true; w.skipSwitcher = true; w.skipPager = true;
    w.noBorder = true;
    if (EXCLUDE_CAPTURE) w.excludeFromCapture = true;
    if (last && workspace.activeWindow === w) workspace.activeWindow = last;
    return;
  }
  if (!isPill(w)) { trackWin(w); sendWindows(); return; }
  if (EXCLUDE_CAPTURE) w.excludeFromCapture = true;
  w.keepAbove = true;
  w.skipTaskbar = true; w.skipSwitcher = true; w.skipPager = true;
  const p = { w: w, moved: false, busy: false, out: "" };
  pills.push(p);
  w.interactiveMoveResizeStarted.connect(() => { p.moved = true; });
  w.frameGeometryChanged.connect(() => place(p));
  w.closed.connect(() => pills.splice(pills.indexOf(p), 1));
  place(p);
  if (Date.now() - wantFocus < 2000) workspace.activeWindow = w;
}
workspace.windowActivated.connect((w) => {
  if (isOverlay(w)) {
    if (last) workspace.activeWindow = last;
    return;
  }
  sendFocus(w);
  sendWindows();
  if (!w || isPill(w) || w.specialWindow || w.desktopWindow || w.dock) return;
  const changed = !last || last.output !== w.output;
  last = w;
  pills.forEach((p) => { if (changed) p.moved = false; place(p); });
  if (pills.length) retint();
});
function sendScreenAreas() {
  const screens = workspace.screens || [];
  const areas = [];
  for (let i = 0; i < screens.length; i++) {
    const s = screens[i];
    const g = s.geometry;
    const a = workspace.clientArea(KWin.PlacementArea, s, workspace.currentDesktop);
    areas.push({
      gx: Math.round(g.x), gy: Math.round(g.y), gw: Math.round(g.width), gh: Math.round(g.height),
      ax: Math.round(a.x), ay: Math.round(a.y), aw: Math.round(a.width), ah: Math.round(a.height)
    });
  }
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "ScreenAreas", JSON.stringify(areas));
}
let lastCpT = 0, lastCpX = -99999, lastCpY = -99999;
function sendCursorPos(force) {
  const cp = workspace.cursorPos;
  if (!cp) return;
  const cx = Math.round(cp.x), cy = Math.round(cp.y);
  const now = Date.now();
  if (!force && (now - lastCpT < 90 || (Math.abs(cx - lastCpX) < 4 && Math.abs(cy - lastCpY) < 4))) return;
  lastCpT = now; lastCpX = cx; lastCpY = cy;
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "CursorPos", cx, cy);
}
workspace.windowRemoved.connect(() => sendWindows());
if (workspace.screensChanged) workspace.screensChanged.connect(() => sendScreenAreas());
if (workspace.cursorPosChanged) workspace.cursorPosChanged.connect(() => sendCursorPos(false));
workspace.windowList().forEach(pin);
workspace.windowAdded.connect(pin);
sendFocus(workspace.activeWindow);
sendWindows();
sendScreenAreas();
sendCursorPos(true);
registerShortcut("vyra-toggle", "Vyra: aç / küçült", "Ctrl+Space", function () {
  const w = workspace.windowList().find(isPill);
  const call = (m) => callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", m);
  if (w && w.active) { call("Hide"); return; }
  wantFocus = Date.now();
  if (w) { pills.forEach(place); workspace.activeWindow = w; }
  call("Show");
});
registerShortcut("vyra-stop", "Vyra: acil durdur", "Ctrl+Shift+Escape", function () {
  callDBus("app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Stop");
});
"#;

fn kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"))
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn call(method: &str, args: &[&str]) -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.kde.KWin",
            "--object-path",
            "/Scripting",
        ])
        .args(["--method", &format!("org.kde.kwin.Scripting.{method}")])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn primary_monitor_name() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(ms) = vyra_body::linux::list_monitors() {
        if let Some(m) = ms.into_iter().find(|m| m.primary) {
            return m.name;
        }
    }
    String::new()
}

fn build_script() -> String {
    let s = vyra_core::settings::Settings::load();
    let mon = serde_json::to_string(s.monitor_mode()).unwrap_or_else(|_| "\"auto\"".into());
    let primary = serde_json::to_string(&primary_monitor_name()).unwrap_or_else(|_| "\"\"".into());
    SCRIPT_TMPL
        .replace("__TARGET_MONITOR__", &mon)
        .replace("__PRIMARY_MONITOR__", &primary)
        .replace(
            "__EXCLUDE_CAPTURE__",
            if exclude_capture() { "true" } else { "false" },
        )
}

/// Panel ekran görüntüsünden dışlanır; hata ayıklarken `VYRA_SHOW_IN_CAPTURE=1` ile görünür kılınabilir.
fn exclude_capture() -> bool {
    std::env::var_os("VYRA_SHOW_IN_CAPTURE").is_none()
}

/// Betiği yükler (önceki kalıntıyı önce kaldırır). Arayüzü bekletmez.
pub fn pin() {
    if !kde() {
        return;
    }
    let script = build_script();
    std::thread::spawn(move || {
        let path = vyra_core::ipc::data_dir().join("kwin-pill.js");
        if std::fs::write(&path, script).is_err() {
            return;
        }
        call("unloadScript", &[NAME]);
        if call("loadScript", &[&path.display().to_string(), NAME]) {
            call("start", &[]);
        }
    });
}

/// Monitör ayarı değiştiğinde betiği yeniden yükler: panel hemen seçilen monitöre geçer.
pub fn reload() {
    pin();
}

pub fn unpin() {
    if kde() {
        call("unloadScript", &[NAME]);
    }
}

/// KDE Wayland: "Vyra Overlay" penceresini hedef monitörün tam ekran geometrisine yerleştirir (odak çalmaz).
#[cfg(target_os = "linux")]
pub fn position_overlay(x: i32, y: i32, w: i32, h: i32) {
    if !kde() {
        return;
    }
    let excl = exclude_capture();
    let js = format!(
        "const ws = workspace.windowList();\n\
         for (let i = 0; i < ws.length; i++) {{\n\
           const win = ws[i];\n\
           if (win && win.caption === 'Vyra Overlay' && String(win.resourceClass).toLowerCase().indexOf('vyra') >= 0) {{\n\
             win.keepAbove = true;\n\
             win.skipTaskbar = true; win.skipSwitcher = true; win.skipPager = true;\n\
             win.noBorder = true;\n\
             win.excludeFromCapture = {excl};\n\
             win.frameGeometry = {{ x: {x}, y: {y}, width: {w}, height: {h} }};\n\
             const fg = win.frameGeometry;\n\
             callDBus('app.vyra.desktop.Pill', '/app/vyra/Pill', 'app.vyra.Pill', 'OverlayOrigin', Math.round(fg.x), Math.round(fg.y));\n\
             break;\n\
           }}\n\
         }}\n"
    );
    let path = vyra_core::ipc::data_dir().join("kwin-ov.js");
    if std::fs::write(&path, js).is_ok() {
        call("unloadScript", &["vyra-ov"]);
        let _ = call("loadScript", &[&path.display().to_string(), "vyra-ov"]) && call("start", &[]);
        call("unloadScript", &["vyra-ov"]);
    }
}

/// KWin üzerinden hedef pencerede işlem yapar (`focus`, `close`, `minimize`, `maximize`, `move`,
/// `tile_top`, `tile_bottom`, `tile_left`, `tile_right`, `tile_tl`, `tile_tr`, `tile_bl`, `tile_br`).
pub fn window_action(target: &str, action: &str, monitor: Option<&str>) -> Result<String, String> {
    if !kde() {
        return Err("pencere kontrolü yalnız KDE Wayland'da destekleniyor".into());
    }
    let wins = vyra_core::focus::read_windows();
    let w = vyra_core::focus::find_window(&wins, target)
        .ok_or_else(|| format!("\"{target}\" ile eşleşen açık pencere bulunamadı"))?;
    let id_json = serde_json::to_string(&w.id).map_err(|e| e.to_string())?;
    let mon_json = serde_json::to_string(monitor.unwrap_or("")).map_err(|e| e.to_string())?;
    let (body, done) = match action.trim().to_lowercase().as_str() {
        "focus" | "" => (
            "w.minimized = false; workspace.activeWindow = w;".to_string(),
            format!(
                "{} (\"{}\") odaklandı — ekran: {} ({},{},{},{})",
                w.class, w.caption, w.output, w.x, w.y, w.w, w.h
            ),
        ),
        "close" => (
            "w.closeWindow();".to_string(),
            format!("{} (\"{}\") kapatıldı", w.class, w.caption),
        ),
        "minimize" => (
            "w.minimized = true;".to_string(),
            format!("{} (\"{}\") küçültüldü", w.class, w.caption),
        ),
        "maximize" => (
            "w.minimized = false; workspace.activeWindow = w; w.setMaximize(false, false); w.setMaximize(true, true);".to_string(),
            format!("{} (\"{}\") büyütüldü", w.class, w.caption),
        ),
        "move" => {
            let primary_json =
                serde_json::to_string(&primary_monitor_name()).unwrap_or_else(|_| "\"\"".into());
            (
                format!(
                    "const screens = workspace.screens || [];\n\
                     let dst = null;\n\
                     const want = {mon_json}.toLowerCase();\n\
                     const primaryName = {primary_json}.toLowerCase();\n\
                     for (let j = 0; j < screens.length; j++) {{\n\
                       if (String(screens[j].name).toLowerCase() === want) {{ dst = screens[j]; break; }}\n\
                     }}\n\
                     if (!dst && screens.length > 0) {{\n\
                       if (want === 'sol' || want === 'left') dst = screens.reduce((a, b) => a.geometry.x < b.geometry.x ? a : b);\n\
                       else if (want === 'sag' || want === 'sağ' || want === 'right') dst = screens.reduce((a, b) => a.geometry.x > b.geometry.x ? a : b);\n\
                       else if (want === 'primary' || want === 'ana') {{\n\
                         for (let j = 0; j < screens.length; j++) {{\n\
                           if (primaryName && String(screens[j].name).toLowerCase() === primaryName) {{ dst = screens[j]; break; }}\n\
                         }}\n\
                         if (!dst) dst = screens[0];\n\
                       }}\n\
                     }}\n\
                     if (dst) {{\n\
                       const curArea = workspace.clientArea(KWin.PlacementArea, w.output, workspace.currentDesktop);\n\
                       const wasMax = curArea && w.frameGeometry.width >= curArea.width - 24 && w.frameGeometry.height >= curArea.height - 24;\n\
                       w.minimized = false;\n\
                       w.setMaximize(false, false);\n\
                       const area = workspace.clientArea(KWin.PlacementArea, dst, workspace.currentDesktop);\n\
                       const fg = w.frameGeometry;\n\
                       const nw = Math.min(fg.width, area.width);\n\
                       const nh = Math.min(fg.height, area.height);\n\
                       w.frameGeometry = {{ x: area.x + Math.round((area.width - nw) / 2), y: area.y + Math.round((area.height - nh) / 2), width: nw, height: nh }};\n\
                       workspace.activeWindow = w;\n\
                       if (wasMax) {{ w.setMaximize(true, true); }}\n\
                     }}"
                ),
                format!("{} (\"{}\") {} ekranına taşındı", w.class, w.caption, monitor.unwrap_or("hedef")),
            )
        }
        "tile_top" | "tile_bottom" | "tile_left" | "tile_right" | "tile_tl" | "tile_tr"
        | "tile_bl" | "tile_br" => {
            let primary_json =
                serde_json::to_string(&primary_monitor_name()).unwrap_or_else(|_| "\"\"".into());
            let tile_pos = action.trim().to_lowercase();
            let rect_expr = match tile_pos.as_str() {
                "tile_top" => "{ x: area.x, y: area.y, width: area.width, height: Math.floor(area.height / 2) }",
                "tile_bottom" => "{ x: area.x, y: area.y + Math.floor(area.height / 2), width: area.width, height: area.height - Math.floor(area.height / 2) }",
                "tile_left" => "{ x: area.x, y: area.y, width: Math.floor(area.width / 2), height: area.height }",
                "tile_right" => "{ x: area.x + Math.floor(area.width / 2), y: area.y, width: area.width - Math.floor(area.width / 2), height: area.height }",
                "tile_tl" => "{ x: area.x, y: area.y, width: Math.floor(area.width / 2), height: Math.floor(area.height / 2) }",
                "tile_tr" => "{ x: area.x + Math.floor(area.width / 2), y: area.y, width: area.width - Math.floor(area.width / 2), height: Math.floor(area.height / 2) }",
                "tile_bl" => "{ x: area.x, y: area.y + Math.floor(area.height / 2), width: Math.floor(area.width / 2), height: area.height - Math.floor(area.height / 2) }",
                _ => "{ x: area.x + Math.floor(area.width / 2), y: area.y + Math.floor(area.height / 2), width: area.width - Math.floor(area.width / 2), height: area.height - Math.floor(area.height / 2) }",
            };
            (
                format!(
                    "const screens = workspace.screens || [];\n\
                     let dst = w.output;\n\
                     const want = {mon_json}.toLowerCase();\n\
                     const primaryName = {primary_json}.toLowerCase();\n\
                     if (want) {{\n\
                       let found = null;\n\
                       for (let j = 0; j < screens.length; j++) {{\n\
                         if (String(screens[j].name).toLowerCase() === want) {{ found = screens[j]; break; }}\n\
                       }}\n\
                       if (!found && screens.length > 0) {{\n\
                         if (want === 'sol' || want === 'left') found = screens.reduce((a, b) => a.geometry.x < b.geometry.x ? a : b);\n\
                         else if (want === 'sag' || want === 'sağ' || want === 'right') found = screens.reduce((a, b) => a.geometry.x > b.geometry.x ? a : b);\n\
                         else if (want === 'primary' || want === 'ana') {{\n\
                           for (let j = 0; j < screens.length; j++) {{\n\
                             if (primaryName && String(screens[j].name).toLowerCase() === primaryName) {{ found = screens[j]; break; }}\n\
                           }}\n\
                           if (!found) found = screens[0];\n\
                         }}\n\
                       }}\n\
                       if (found) dst = found;\n\
                     }}\n\
                     if (dst) {{\n\
                       w.minimized = false;\n\
                       w.setMaximize(false, false);\n\
                       const area = workspace.clientArea(KWin.PlacementArea, dst, workspace.currentDesktop);\n\
                       w.frameGeometry = {rect_expr};\n\
                       workspace.activeWindow = w;\n\
                     }}"
                ),
                format!(
                    "{} (\"{}\") {} olarak hizalandı{}",
                    w.class,
                    w.caption,
                    tile_pos,
                    monitor
                        .filter(|m| !m.is_empty())
                        .map(|m| format!(" ({m})"))
                        .unwrap_or_default()
                ),
            )
        }
        a => return Err(format!("bilinmeyen pencere işlemi: {a} (focus, close, minimize, maximize, move, tile_top, tile_bottom, tile_left, tile_right, tile_tl, tile_tr, tile_bl, tile_br)")),
    };
    let js = format!(
        "const ws = workspace.windowList();\n\
         for (let i = 0; i < ws.length; i++) {{\n\
           const w = ws[i];\n\
           if (String(w.internalId) === {id_json}) {{\n\
             {body}\n\
             break;\n\
           }}\n\
         }}\n"
    );
    // Sabit dosya adı ve betik adı kullanılır: eşzamanlı iki çağrı birbirinin betiğini ezmesin.
    static ACT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = ACT_LOCK.lock_safe();
    let path = vyra_core::ipc::data_dir().join("kwin-act.js");
    std::fs::write(&path, js).map_err(|e| e.to_string())?;
    call("unloadScript", &["vyra-act"]);
    let ok = call("loadScript", &[&path.display().to_string(), "vyra-act"]) && call("start", &[]);
    call("unloadScript", &["vyra-act"]);
    if ok {
        std::thread::sleep(std::time::Duration::from_millis(70));
        Ok(done)
    } else {
        Err("KWin pencere işlemini yürütemedi".into())
    }
}

/// Kısayolun çağırdığı D-Bus yöntemleri (argümansız: KWin dizi argümanını `av` gönderir, çoğu arayüz `as` bekler).
#[cfg(target_os = "linux")]
pub fn serve(app: tauri::AppHandle) {
    struct Pill(tauri::AppHandle);
    #[zbus::interface(name = "app.vyra.Pill")]
    impl Pill {
        fn show(&self) {
            let a = self.0.clone();
            let _ = self.0.run_on_main_thread(move || crate::show_pill(&a));
            tint(self.0.clone());
        }
        /// Panelin monitörü (x, y, genişlik, yükseklik): arka plan rengi buradan örneklenir.
        /// KWin geometriyi tam sayı (`iiii`) gönderir.
        fn retint(&self, x: i32, y: i32, w: i32, h: i32, top: i32) {
            *MON.lock_safe() = Some((x, y, w, h, top));
            tint(self.0.clone());
        }
        /// Odaktaki pencere (KWin betiği her değişimde çağırır); MCP yazmadan önce okur.
        fn focus(&self, id: String, class: String, caption: String, output: String) {
            vyra_core::focus::write_with_output(&id, &class, &caption, &output);
        }
        /// Açık pencerelerin güncel geometrileri (Wayland AT-SPI hizalama + `windows` aracı için).
        fn windows(&self, json: String) {
            vyra_core::focus::write_windows_json(&json);
        }
        /// Belirli bir pencereyi KWin üzerinden odakla/kapat/büyüt/küçült/taşı.
        fn window_action(&self, target: String, action: String, monitor: String) -> String {
            let mon = (!monitor.is_empty()).then_some(monitor.as_str());
            match window_action(&target, &action, mon) {
                Ok(m) => m,
                Err(e) => format!("ERR:{e}"),
            }
        }
        /// Eski FocusWindow çağrısı (geriye dönük uyumluluk).
        fn focus_window(&self, target: String) -> String {
            self.window_action(target, "focus".into(), String::new())
        }
        /// Durdur: düğmeyle aynı (genel kısayol ve testler için).
        fn stop(&self) {
            crate::stop_all(&self.0);
        }
        /// KWin'in `Vyra Overlay` penceresini gerçekte koyduğu üst-sol konum (üst panel ofsetini sıfırlar).
        fn overlay_origin(&self, x: i32, y: i32) {
            crate::overlay_linux::set_actual_origin(x, y);
        }
        /// KWin'in her monitör için bildirdiği gerçek `PlacementArea` geometrileri (1. karede 0 px hiza).
        fn screen_areas(&self, json: String) {
            crate::overlay_linux::set_screen_areas(&json);
        }
        /// Gerçek işletim sistemi imleç konumu (`workspace.cursorPosChanged`, ışınlanmasız hareket için).
        fn cursor_pos(&self, x: i32, y: i32) {
            vyra_core::cursor_fx::write_cursor_pos(x, y);
        }
        fn hide(&self) {
            use tauri::Manager;
            if let Some(w) = self.0.get_webview_window("pill") {
                crate::blur::detach();
                let _ = w.hide();
            }
        }
    }
    if !kde() {
        return;
    }
    // Dinamik duvar kağıdı ve tema değişimi için ara ara tazele (panel görünürken).
    let a = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(120));
        use tauri::Manager;
        if a.get_webview_window("pill")
            .is_some_and(|w| w.is_visible().unwrap_or(false))
        {
            tint(a.clone());
        }
    });
    std::thread::spawn(move || {
        let conn = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(BUS))
            .and_then(|b| b.serve_at("/app/vyra/Pill", Pill(app)))
            .and_then(|b| b.build());
        match conn {
            // Bağlantı yaşadıkça yöntemler çalışır; iş parçacığı yalnız onu tutar.
            Ok(_c) => loop {
                std::thread::park();
            },
            Err(e) => eprintln!("[vyra] kısayol servisi açılamadı: {e}"),
        }
    });
}

/// Panelin monitörü (x, y, genişlik, yükseklik) ve üst çubuk yüksekliği.
#[cfg(target_os = "linux")]
type Mon = (i32, i32, i32, i32, i32);
#[cfg(target_os = "linux")]
static MON: std::sync::Mutex<Option<Mon>> = std::sync::Mutex::new(None);

/// Panelin arkasındaki rengi örnekler ve arayüze `pill-tint` olarak gönderir (aynı anda tek örnekleme).
#[cfg(target_os = "linux")]
pub fn tint(app: tauri::AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri::Emitter;
    static BUSY: AtomicBool = AtomicBool::new(false);
    if MON.lock_safe().is_none() || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    // Pencere geçişlerinde art arda istek gelir: kısa bekleyip en son durumu bir kez örnekle
    // (ekran görüntüsü her biri ~0,3 sn CPU).
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let Some((x, y, w, h, top)) = *MON.lock_safe() else {
            BUSY.store(false, Ordering::SeqCst);
            return;
        };
        let origin = app
            .available_monitors()
            .ok()
            .and_then(|ms| {
                let xs = ms.iter().map(|m| m.position().x).min()?;
                let ys = ms.iter().map(|m| m.position().y).min()?;
                Some((xs, ys))
            })
            .unwrap_or((0, 0));
        match vyra_body::shot::backdrop((x, y, w, h), origin, 230, top) {
            Ok(([r, g, b], c)) => {
                let _ = app.emit(
                    "pill-tint",
                    serde_json::json!({ "r": r, "g": g, "b": b, "under": c }),
                );
            }
            Err(e) => eprintln!("[vyra] arka renk okunamadı: {e}"),
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}
