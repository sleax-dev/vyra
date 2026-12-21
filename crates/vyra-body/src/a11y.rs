//! Linux erişilebilirlik ağacı (AT-SPI): `snapshot` için öğeleri toplar.
//! Wayland'da uygulamalar koordinatları pencereye göre `(0,0)` tabanlı bildirebilir;
//! KWin'den gelen gerçek pencere konumlarıyla (`windows.json`) küresel ekran koordinatlarına hizalanır.
use atspi::{
    proxy::{
        accessible::AccessibleProxy, action::ActionProxy, component::ComponentProxy,
        text::TextProxy,
    },
    AccessibilityConnection, CoordType, Interface, Role, State,
};
use std::collections::HashMap;
use vyra_core::{
    body::{BodyResult, Node},
    focus::WindowInfo,
    launch::fold,
};
use zbus::proxy::CacheProperties;

/// Sayıyla çağrılabilecek öğe: erişilebilirlik adresi, eylemi var mı, gerçek ekran merkezi ve ait olduğu pencere.
#[derive(Clone, Debug)]
pub struct Ref {
    pub bus: String,
    pub path: String,
    pub action: bool,
    pub is_input: bool,
    pub win_id: Option<String>,
    pub center: Option<(i32, i32)>,
}
pub type Centers = HashMap<u32, Ref>;

fn interesting(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::ToggleButton
            | Role::CheckBox
            | Role::RadioButton
            | Role::Menu
            | Role::PopupMenu
            | Role::MenuItem
            | Role::CheckMenuItem
            | Role::RadioMenuItem
            | Role::Link
            | Role::Entry
            | Role::PasswordText
            | Role::Text
            | Role::ComboBox
            | Role::PageTab
            | Role::ListItem
            | Role::TreeItem
            | Role::TableCell
            | Role::Heading
            | Role::Label
            | Role::Slider
            | Role::SpinButton
            | Role::DocumentWeb
    )
}

fn is_nav_role(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::ToggleButton
            | Role::Link
            | Role::PageTab
            | Role::TreeItem
            | Role::MenuItem
            | Role::CheckMenuItem
            | Role::RadioMenuItem
            | Role::Entry
            | Role::ComboBox
    )
}

/// Çok kelimeli veya iki dilli aramaları (`"Arkadaşlar Friends"`, `"Tümü|All"`) esnekçe eşleştirir.
pub fn query_tokens(raw: &str) -> Vec<String> {
    raw.split(|c: char| c.is_whitespace() || matches!(c, '|' | ',' | '/' | ';'))
        .map(fold)
        .filter(|t| t.chars().count() >= 3)
        .collect()
}

pub fn query_matches(name: &str, text: Option<&str>, full: &str, tokens: &[String]) -> bool {
    let fnm = fold(name);
    if fnm.contains(full) {
        return true;
    }
    let ftx = text.map(fold);
    if ftx.as_deref().is_some_and(|t| t.contains(full)) {
        return true;
    }
    if tokens.len() >= 2 {
        return tokens
            .iter()
            .any(|tok| fnm.contains(tok) || ftx.as_deref().is_some_and(|t| t.contains(tok)));
    }
    false
}

fn is_popup_toplevel(role: Role) -> bool {
    matches!(
        role,
        Role::Menu | Role::PopupMenu | Role::Window | Role::ComboBox | Role::Dialog | Role::Alert
    )
}

fn is_input_role(role: Role) -> bool {
    matches!(
        role,
        Role::Entry | Role::Text | Role::PasswordText | Role::ComboBox | Role::SpinButton
    )
}

async fn proxy<'a>(
    conn: &'a zbus::Connection,
    name: &str,
    path: &str,
) -> Result<AccessibleProxy<'a>, zbus::Error> {
    AccessibleProxy::builder(conn)
        .destination(name.to_owned())?
        .path(path.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Esnek uygulama adı eşleştirmesi: "Zen Browser" ↔ "Zen", "Discord" ↔ "discord-phoenix".
pub fn app_matches(app_name: &str, query: &str) -> bool {
    let a = fold(app_name);
    let q = fold(query);
    if a.is_empty() || q.is_empty() {
        return false;
    }
    if a.contains(&q) || (a.len() >= 2 && q.contains(&a)) {
        return true;
    }
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(fold)
        .filter(|t| {
            t.len() >= 2
                && !matches!(
                    t.as_str(),
                    "browser" | "tarayici" | "app" | "uygulama" | "pencere" | "window"
                )
        })
        .collect();
    tokens
        .iter()
        .any(|t| a.contains(t) || (a.len() >= 2 && t.contains(&a)))
}

type Rect = (i32, i32, i32, i32);

/// AT-SPI penceresini KWin `windows.json` kaydıyla eşleştirip (pencere id, koordinat kayması) bulur.
fn match_kwin_window(
    app_name: &str,
    win_title: &str,
    win_rect: Option<Rect>,
    kwins: &[WindowInfo],
) -> (Option<String>, Option<Rect>) {
    let fa = fold(app_name);
    let ft = fold(win_title);
    let mut best: Option<(i32, &WindowInfo)> = None;
    for kw in kwins {
        let fc = fold(&kw.class);
        let fcap = fold(&kw.caption);
        let mut s = 0i32;
        if !ft.is_empty() && fcap == ft {
            s += 100;
        } else if !ft.is_empty() && (fcap.contains(&ft) || ft.contains(&fcap)) {
            s += 70;
        }
        if !fa.is_empty() && !fc.is_empty() && (fc == fa || fc.contains(&fa) || fa.contains(&fc)) {
            s += 50;
        }
        if s == 0 {
            continue;
        }
        if let Some((_, _, rw, rh)) = win_rect {
            if (kw.cw - rw).abs() <= 40 && (kw.ch - rh).abs() <= 80 {
                s += 30;
            }
        }
        if !kw.minimized {
            s += 5;
        }
        if kw.active {
            s += 3;
        }
        if best.is_none_or(|(bs, _)| s > bs) {
            best = Some((s, kw));
        }
    }
    match best {
        Some((_, kw)) => (Some(kw.id.clone()), Some((kw.cx, kw.cy, kw.cw, kw.ch))),
        None => (None, None),
    }
}

/// Pencere-içi (Wayland) koordinatı KWin istemci alanına göre küresel ekran koordinatına kaydırır.
/// AT-SPI zaten küresel koordinat veriyorsa (ör. X11 veya XWayland) dokunmaz.
fn adjust_rect(
    rect: (i32, i32, i32, i32),
    win_rect: Option<(i32, i32, i32, i32)>,
    kwin_client: Option<(i32, i32, i32, i32)>,
) -> (i32, i32, i32, i32) {
    let Some((cx, cy, cw, ch)) = kwin_client else {
        return rect;
    };
    if cx.abs() <= 16 && cy.abs() <= 16 {
        return rect; // pencere zaten (0,0)'da; yerel ile küresel aynı
    }
    // 1) Üst pencere koordinatı kontrolü:
    if let Some((wx, wy, _, _)) = win_rect {
        if (wx - cx).abs() <= 40 && (wy - cy).abs() <= 40 {
            return rect; // AT-SPI zaten küresel
        }
        // Qt/Wayland çerçeveleri (Whatsie/Spotify vb.) üst çubuk yüksekliği (26-80 px) kadar wy bildirebilir.
        if wx.abs() <= 40 && wy.abs() <= 100 {
            return (rect.0 + cx - wx, rect.1 + cy - wy, rect.2, rect.3);
        }
    }
    // 2) Üst pencere rect'i yoksa veya tutarsızsa: öğe (0..cw, 0..ch) içinde ama KWin penceresi dışında kalıyorsa kaydır.
    let inside_local = rect.0 >= -16 && rect.1 >= -16 && rect.0 < cw + 32 && rect.1 < ch + 32;
    let inside_global =
        rect.0 >= cx - 16 && rect.1 >= cy - 16 && rect.0 < cx + cw + 32 && rect.1 < cy + ch + 32;
    if inside_local && !inside_global {
        (rect.0 + cx, rect.1 + cy, rect.2, rect.3)
    } else if rect.0 >= cx - 16 && rect.0 < cx + cw + 32 && rect.1 >= -16 && rect.1 < cy && cy >= 24
    {
        // Nadir hibrit durum (Qt WebEngine): x zaten monitör x'inde, y istemci-içi 0-tabanlı.
        (rect.0, rect.1 + cy, rect.2, rect.3)
    } else {
        rect
    }
}

static A11Y_CONN: std::sync::OnceLock<tokio::sync::Mutex<Option<AccessibilityConnection>>> =
    std::sync::OnceLock::new();

/// Kalıcı AT-SPI bağlantısı: her `snapshot`/`do_action` çağrısında yeniden D-Bus el sıkışması yapmaz.
async fn shared_a11y() -> BodyResult<AccessibilityConnection> {
    let cell = A11Y_CONN.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut g = cell.lock().await;
    if let Some(c) = g.as_ref() {
        return Ok(c.clone());
    }
    let c = AccessibilityConnection::new()
        .await
        .map_err(|e| format!("erişilebilirlik veri yoluna bağlanılamadı: {e}"))?;
    *g = Some(c.clone());
    Ok(c)
}

async fn reset_shared_a11y() {
    if let Some(cell) = A11Y_CONN.get() {
        *cell.lock().await = None;
    }
}

/// Erişilebilirlikte penceresi olan uygulamaların adları (ajan boş sonuç alınca yol göstermek için).
pub async fn list_apps() -> BodyResult<Vec<String>> {
    let mut a11y = shared_a11y().await?;
    let root = match a11y.root_accessible_on_registry().await {
        Ok(r) => r,
        Err(_) => {
            reset_shared_a11y().await;
            a11y = shared_a11y().await?;
            a11y.root_accessible_on_registry()
                .await
                .map_err(|e| e.to_string())?
        }
    };
    let conn = a11y.connection();
    let mut out = vec![];
    for a in root.get_children().await.unwrap_or_default() {
        let (Some(bus), path) = (a.name_as_str(), a.path_as_str()) else {
            continue;
        };
        let Ok(ap) = proxy(conn, bus, path).await else {
            continue;
        };
        if !ap.get_children().await.unwrap_or_default().is_empty() {
            let n = ap.name().await.unwrap_or_default();
            if !n.is_empty() && !n.to_lowercase().contains("vyra") && !out.contains(&n) {
                out.push(n);
            }
        }
    }
    Ok(out)
}

/// `app`: uygulama adında geçen metin (boşsa etkin pencere; odak Vyra'daysa son etkin pencere).
/// `query`: verilirse yalnız adında/metninde eşleşen öğeler derinlemesine (1500 düğüme kadar) aranır.
pub async fn snapshot(
    app: Option<&str>,
    query: Option<&str>,
    max_nodes: usize,
) -> BodyResult<(Vec<Node>, Centers)> {
    let mut a11y = shared_a11y().await?;
    let root = match a11y.root_accessible_on_registry().await {
        Ok(r) => r,
        Err(_) => {
            reset_shared_a11y().await;
            a11y = shared_a11y().await?;
            a11y.root_accessible_on_registry()
                .await
                .map_err(|e| e.to_string())?
        }
    };
    let conn = a11y.connection();
    let apps = root.get_children().await.map_err(|e| e.to_string())?;
    let kwins = vyra_core::focus::read_windows();
    let want_raw = app.map(str::trim).filter(|s| !s.is_empty());
    let query_raw = query.map(str::trim).filter(|s| !s.is_empty());
    let query_fold = query_raw.map(fold);
    let query_toks = query_raw.map(query_tokens).unwrap_or_default();

    // `app` verilmediyse: Wayland'da birçok uygulama (Electron/Chromium/Whatsie) AT-SPI'da State::Active
    // bildirmez; bu yüzden KWin'in bildirdiği gerçek etkin pencereye (ve vision_scope ayarına) yaslan.
    let inferred_app: Option<String> = if want_raw.is_none() {
        let s = vyra_core::settings::Settings::load();
        let active_focus = vyra_core::focus::read();
        let active_is_vyra = active_focus
            .as_ref()
            .is_some_and(|f| f.class.to_lowercase().contains("vyra"));
        if s.vision_mode() == "pill" {
            let pill_mon = s.monitor_mode();
            kwins
                .iter()
                .find(|w| {
                    !w.minimized
                        && !w.class.to_lowercase().contains("vyra")
                        && (pill_mon == "auto"
                            || pill_mon == "primary"
                            || w.output.eq_ignore_ascii_case(pill_mon))
                })
                .map(|w| w.class.clone())
        } else if !active_is_vyra {
            active_focus.map(|f| f.class)
        } else {
            kwins
                .iter()
                .find(|w| !w.minimized && !w.class.to_lowercase().contains("vyra"))
                .map(|w| w.class.clone())
        }
    } else {
        None
    };

    let want = want_raw.or(inferred_app.as_deref());
    let (mut nodes, mut centers) = (Vec::new(), Centers::new());
    let mut fallback: (Vec<Node>, Centers) = (Vec::new(), Centers::new());
    let mut visited = 0usize;
    let visit_limit = if query_fold.is_some() {
        3500
    } else {
        max_nodes * 8 + 250
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2500);
    for a in apps {
        let (Some(bus), path) = (a.name_as_str(), a.path_as_str()) else {
            continue;
        };
        let Ok(ap) = proxy(conn, bus, path).await else {
            continue;
        };
        let name = ap.name().await.unwrap_or_default();
        if want.is_none() && name.to_lowercase().contains("vyra") {
            continue;
        }
        let app_ok = match want {
            Some(w) => app_matches(&name, w),
            None => true,
        };
        for win in ap.get_children().await.unwrap_or_default() {
            let (Some(wb), wp) = (win.name_as_str(), win.path_as_str()) else {
                continue;
            };
            let Ok(wproxy) = proxy(conn, wb, wp).await else {
                continue;
            };
            let (wtitle, wrole, wstate) =
                tokio::join!(wproxy.name(), wproxy.get_role(), wproxy.get_state());
            let wtitle = wtitle.unwrap_or_default();
            let is_popup = wrole.is_ok_and(is_popup_toplevel)
                && wstate.as_ref().is_ok_and(|s| s.contains(State::Showing));
            if !app_ok && !want.is_some_and(|w| app_matches(&wtitle, w)) {
                continue;
            }
            if want.is_none() && !is_popup && !wstate.is_ok_and(|s| s.contains(State::Active)) {
                continue;
            }
            let wrect = get_extents(conn, wb, wp).await;
            let (win_id, kwin_client) = match_kwin_window(&name, &wtitle, wrect, &kwins);
            let ctx = WalkCtx {
                win_id,
                win_rect: wrect,
                kwin_client,
                query: query_fold.as_deref(),
                query_tokens: &query_toks,
                visit_limit,
                deadline,
            };
            walk(
                conn,
                wb.to_owned(),
                wp.to_owned(),
                0,
                is_popup,
                max_nodes,
                &ctx,
                &mut visited,
                &mut nodes,
                &mut centers,
                &mut fallback,
            )
            .await;
            if nodes.len() >= max_nodes
                || visited >= visit_limit
                || std::time::Instant::now() >= deadline
            {
                if query_fold.is_some() && nodes.is_empty() && !fallback.0.is_empty() {
                    return Ok(fallback);
                }
                return Ok((nodes, centers));
            }
        }
    }
    if query_fold.is_some() && nodes.is_empty() && !fallback.0.is_empty() {
        return Ok(fallback);
    }
    Ok((nodes, centers))
}

struct WalkCtx<'q> {
    win_id: Option<String>,
    win_rect: Option<(i32, i32, i32, i32)>,
    kwin_client: Option<(i32, i32, i32, i32)>,
    query: Option<&'q str>,
    query_tokens: &'q [String],
    visit_limit: usize,
    deadline: std::time::Instant,
}

async fn get_extents(
    conn: &zbus::Connection,
    bus: &str,
    path: &str,
) -> Option<(i32, i32, i32, i32)> {
    let b = ComponentProxy::builder(conn)
        .destination(bus.to_owned())
        .ok()?
        .path(path.to_owned())
        .ok()?;
    let c = b.cache_properties(CacheProperties::No).build().await.ok()?;
    c.get_extents(CoordType::Screen)
        .await
        .ok()
        .filter(|r| r.2 > 0 && r.3 > 0)
}

/// Bir düğüm pencerenin görünür alanında mı? (Ekran dışı kaydırılmış sohbet satırlarını temizler.)
fn in_viewport(rect: Option<Rect>, kwin_client: Option<Rect>) -> bool {
    let (Some((x, y, w, h)), Some((cx, cy, cw, ch))) = (rect, kwin_client) else {
        return true;
    };
    if cw <= 0 || ch <= 0 {
        return true;
    }
    x + w > cx - 4 && x < cx + cw + 4 && y + h > cy - 4 && y < cy + ch + 4
}

/// Düğüm rolünü anlamsal olarak etiketler:
/// - `dialog><role>`: açılır pencere/modal içindeki öğe (ana araç çubuğundan net ayrılır)
/// - `window-close-button`: pencere başlık çubuğundaki uygulama kapatma (`×`) düğmesi
/// - `toolbar-toggle`: üst araç çubuğundaki kalıcı panel/kenar çubuğu aç-kapa düğmesi (örn. "Kullanıcı Profilini Gizle")
fn classify_role(
    role: Role,
    name: &str,
    rect: Option<Rect>,
    kwin_client: Option<Rect>,
    in_dialog: bool,
) -> String {
    let base = format!("{role:?}").to_lowercase();
    if in_dialog {
        return format!("dialog>{base}");
    }
    if let (Some((x, y, w, _h)), Some((cx, cy, cw, _ch))) = (rect, kwin_client) {
        let fnm = fold(name);
        if role == Role::Button
            && y < cy + 48
            && (x + w >= cx + cw - 150 || x <= cx + 120)
            && matches!(
                fnm.as_str(),
                "kapat"
                    | "close"
                    | "schliessen"
                    | "fermer"
                    | "cerrar"
                    | "chiudi"
                    | "fechar"
                    | "закрыть"
                    | "閉じる"
                    | "关闭"
            )
        {
            return "window-close-button".into();
        }
        if matches!(role, Role::Button | Role::ToggleButton)
            && y < cy + 92
            && [
                "gizle",
                "goster",
                "hide",
                "show",
                "toggle",
                "sidebar",
                "kenar",
                "panel",
                "ausblenden",
                "masquer",
                "ocultar",
                "скрыть",
            ]
            .iter()
            .any(|k| fnm.contains(k))
        {
            return "toolbar-toggle".into();
        }
    }
    base
}

#[allow(clippy::too_many_arguments)]
fn walk<'a>(
    conn: &'a zbus::Connection,
    bus: String,
    path: String,
    depth: u32,
    in_dialog: bool,
    max: usize,
    ctx: &'a WalkCtx<'a>,
    visited: &'a mut usize,
    out: &'a mut Vec<Node>,
    centers: &'a mut Centers,
    fallback: &'a mut (Vec<Node>, Centers),
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>> {
    Box::pin(async move {
        if out.len() >= max
            || depth > 40
            || *visited >= ctx.visit_limit
            || std::time::Instant::now() >= ctx.deadline
        {
            return;
        }
        *visited += 1;
        let Ok(p) = proxy(conn, &bus, &path).await else {
            return;
        };
        // Düğümün temel özelliklerini tek turda paralel sor (AT-SPI ~2,5-3× hızlanır).
        let (role_r, state_r, name_r, children_r) =
            tokio::join!(p.get_role(), p.get_state(), p.name(), p.get_children());
        let mut child_in_dialog = in_dialog;
        if let (Ok(role), Ok(state)) = (role_r, state_r) {
            if depth > 0 && !state.contains(State::Showing) {
                return;
            }
            if matches!(
                role,
                Role::Dialog | Role::Alert | Role::PopupMenu | Role::Menu | Role::Notification
            ) || state.contains(State::Modal)
            {
                child_in_dialog = true;
            }
            let name = name_r.unwrap_or_default();
            let clickable_container = !name.is_empty()
                && matches!(role, Role::Panel | Role::Section | Role::Image)
                && state.contains(State::Focusable);
            if (interesting(role) || clickable_container)
                && !(name.is_empty()
                    && !matches!(
                        role,
                        Role::Entry | Role::Text | Role::PasswordText | Role::ComboBox
                    ))
            {
                let want_text = matches!(role, Role::Entry | Role::Text);
                let text = if want_text {
                    read_text(conn, &bus, &path).await
                } else {
                    None
                };
                let matches_query = match ctx.query {
                    None => true,
                    Some(q) => query_matches(&name, text.as_deref(), q, ctx.query_tokens),
                };
                let want_fallback = !matches_query
                    && ctx.query.is_some()
                    && out.is_empty()
                    && fallback.0.len() < 36
                    && !name.is_empty()
                    && (is_nav_role(role) || clickable_container);
                if matches_query || want_fallback {
                    let (rect_raw, ifaces) =
                        tokio::join!(get_extents(conn, &bus, &path), p.get_interfaces());
                    // 1×1 / 2×2 ekran okuyucu gizli etiketlerini (sr-only) ve kaydırma dışı INT_MIN öğeleri ele.
                    let sr_only = rect_raw.is_some_and(|(rx, ry, rw, rh)| {
                        (rw <= 2 && rh <= 2) || rx < -100_000 || ry < -100_000
                    });
                    if !sr_only {
                        let rect = rect_raw.map(|r| adjust_rect(r, ctx.win_rect, ctx.kwin_client));
                        if in_viewport(rect, ctx.kwin_client) {
                            let (dst_nodes, dst_centers) = if matches_query {
                                (&mut *out, &mut *centers)
                            } else {
                                (&mut fallback.0, &mut fallback.1)
                            };
                            let id = dst_nodes.len() as u32 + 1;
                            let action = ifaces
                                .map(|i| i.contains(Interface::Action))
                                .unwrap_or(false);
                            dst_centers.insert(
                                id,
                                Ref {
                                    bus: bus.clone(),
                                    path: path.clone(),
                                    action,
                                    is_input: is_input_role(role),
                                    win_id: ctx.win_id.clone(),
                                    center: rect.map(|(x, y, w, h)| (x + w / 2, y + h / 2)),
                                },
                            );
                            dst_nodes.push(Node {
                                id,
                                role: classify_role(
                                    role,
                                    &name,
                                    rect,
                                    ctx.kwin_client,
                                    child_in_dialog,
                                ),
                                name: name.chars().take(80).collect(),
                                rect,
                                text,
                            });
                        }
                    }
                }
            }
        }
        for c in children_r.unwrap_or_default() {
            if out.len() >= max
                || *visited >= ctx.visit_limit
                || std::time::Instant::now() >= ctx.deadline
            {
                break;
            }
            if let (Some(b), cp) = (c.name_as_str(), c.path_as_str()) {
                walk(
                    conn,
                    b.to_owned(),
                    cp.to_owned(),
                    depth + 1,
                    child_in_dialog,
                    max,
                    ctx,
                    visited,
                    out,
                    centers,
                    fallback,
                )
                .await;
            }
        }
    })
}

/// Oturumda erişilebilirlik açık mı (`org.a11y.Status.IsEnabled`).
pub async fn is_enabled() -> BodyResult<bool> {
    let conn = zbus::Connection::session()
        .await
        .map_err(|e| e.to_string())?;
    let st = atspi::proxy::bus::StatusProxy::new(&conn)
        .await
        .map_err(|e| e.to_string())?;
    st.is_enabled().await.map_err(|e| e.to_string())
}

pub async fn set_enabled(on: bool) -> BodyResult<()> {
    atspi::connection::set_session_accessibility(on)
        .await
        .map_err(|e| e.to_string())
}

pub fn is_enabled_blocking() -> bool {
    zbus::block_on(is_enabled()).unwrap_or(false)
}

pub fn set_enabled_blocking(on: bool) -> BodyResult<()> {
    zbus::block_on(set_enabled(on))
}

async fn read_text(conn: &zbus::Connection, bus: &str, path: &str) -> Option<String> {
    let t = TextProxy::builder(conn)
        .destination(bus.to_owned())
        .ok()?
        .path(path.to_owned())
        .ok()?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()?;
    let n = t.character_count().await.ok()?.min(200);
    let s = t.get_text(0, n).await.ok()?;
    (!s.trim().is_empty()).then_some(s)
}

/// Öğenin ilk eylemini (genelde "tıkla/bas") çalıştırır; konuma ve imlece bağlı değildir.
pub async fn do_action(bus: &str, path: &str) -> BodyResult<bool> {
    let a11y = shared_a11y().await?;
    let p = ActionProxy::builder(a11y.connection())
        .destination(bus.to_owned())
        .map_err(|e| e.to_string())?
        .path(path.to_owned())
        .map_err(|e| e.to_string())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(|e| e.to_string())?;
    p.do_action(0).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iki_dilli_cok_kelimeli_sorgu_eslesir() {
        let toks = query_tokens("Arkadaşlar Friends");
        assert!(query_matches(
            "Arkadaşlar",
            None,
            &fold("Arkadaşlar Friends"),
            &toks
        ));
        assert!(query_matches(
            "Friends",
            None,
            &fold("Arkadaşlar Friends"),
            &toks
        ));
        assert!(!query_matches(
            "Ayarlar",
            None,
            &fold("Arkadaşlar Friends"),
            &toks
        ));
        let toks2 = query_tokens("Direkt Mesajlar");
        assert!(query_matches(
            "Direkt Mesajlar",
            None,
            &fold("Direkt Mesajlar"),
            &toks2
        ));
    }

    #[test]
    fn esnek_uygulama_eslestirme() {
        assert!(app_matches("Zen", "Zen Browser"));
        assert!(app_matches("discord-phoenix", "Discord"));
        assert!(app_matches("herdr-app", "Herdr"));
        assert!(!app_matches("herdr-app", "Discord"));
    }

    #[test]
    fn wayland_pencere_ici_koordinat_kuresel_olur() {
        // Discord DP-2'de (1080, 0, 1920x1080), AT-SPI (108, 556, 206, 32) dönmüş:
        let kwin = Some((1080, 0, 1920, 1080));
        assert_eq!(
            adjust_rect((108, 556, 206, 32), Some((0, 0, 1920, 1080)), kwin),
            (1188, 556, 206, 32)
        );
        // Üst pencere rect yoksa da yerel koordinat kaydırılır:
        assert_eq!(
            adjust_rect((108, 556, 206, 32), None, kwin),
            (1188, 556, 206, 32)
        );
        // Zaten küresel koordinat ise (X11) iki kez kaydırılmaz:
        assert_eq!(
            adjust_rect((1188, 556, 206, 32), Some((1080, 0, 1920, 1080)), kwin),
            (1188, 556, 206, 32)
        );
    }

    #[test]
    fn anlamsal_rol_ve_gorunur_alan_ayrimi() {
        let kwin = Some((1080, 0, 1920, 1080));
        // Üst sağ köşedeki pencere kapatma düğmesi:
        assert_eq!(
            classify_role(Role::Button, "Kapat", Some((2968, 26, 32, 32)), kwin, false),
            "window-close-button"
        );
        // Dialog içindeki Kapat düğmesi pencere kapatma değildir:
        assert_eq!(
            classify_role(Role::Button, "Kapat", Some((2968, 26, 32, 32)), kwin, true),
            "dialog>button"
        );
        // DM üst araç çubuğundaki "Kullanıcı Profilini Gizle" düğmesi kalıcı panel aç-kapa düğmesidir:
        assert_eq!(
            classify_role(
                Role::Button,
                "Kullanıcı Profilini Gizle",
                Some((1624, 41, 32, 32)),
                kwin,
                false
            ),
            "toolbar-toggle"
        );
        // Kaydırma dışı (y=-560) sohbet satırları görünür alandan elenir:
        assert!(!in_viewport(Some((324, -560, 1596, 90)), kwin));
        assert!(in_viewport(Some((1448, 73, 89, 20)), kwin));
    }
}
