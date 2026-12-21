//! Ekran görüntüsü: masaüstü aracının PNG'sini veya KWin ham piksellerini alır,
//! istenirse tek bir monitöre kırpar ve uzun kenar `MAX` pikselde JPEG'e küçültür.
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType};
#[cfg(target_os = "linux")]
use std::process::Command;
use vyra_core::body::{BodyResult, Shot};

pub const MAX: u32 = 1280;
/// Çoklu monitörde aynı anda dönen her bir kare için uzun kenar (net, hızlı ve ~%35 daha az görüntü jetonu).
pub const MULTI_MAX: u32 = 1024;

pub type Region = (i32, i32, i32, i32);

/// Sırayla denenen yakalayıcılar: (program, argümanlar; `{}` dosya yolu).
#[cfg(target_os = "linux")]
const TOOLS: &[(&str, &[&str])] = &[
    ("spectacle", &["-b", "-n", "-f", "-o", "{}"]),
    ("grim", &["{}"]),
    ("gnome-screenshot", &["-f", "{}"]),
    ("scrot", &["-o", "{}"]),
    ("import", &["-window", "root", "{}"]),
];

#[cfg(target_os = "linux")]
pub fn capture(bounds: (i32, i32, i32, i32)) -> BodyResult<Shot> {
    capture_region(bounds, None, None)
}

/// `workspace`: tüm masaüstünün mantıksal sınır kutusu `(x, y, w, h)`.
/// `region`: kırpılacak monitör `(x, y, w, h)` veya `None` (tüm masaüstü).
#[cfg(target_os = "linux")]
pub fn capture_region(
    workspace: (i32, i32, i32, i32),
    region: Option<(i32, i32, i32, i32)>,
    monitor: Option<String>,
) -> BodyResult<Shot> {
    let img = screen()?;
    encode_region(&img, workspace, region, monitor, MAX)
}

/// Belirli bir küresel ekran dikdörtgenini 1:1 doğal çözünürlükte (ince 50 px cetvelle) kırpar.
/// KDE Wayland'da önce doğrudan `ScreenShot2.CaptureArea` (yalnız istenen bölge, ~30× az piksel) denenir.
#[cfg(target_os = "linux")]
pub fn capture_crop(workspace: Region, region: Region) -> BodyResult<Shot> {
    if region.2 > 0 && region.3 > 0 {
        if let Ok(img) = kwin_area(region) {
            return encode_region_with_step(&img, region, None, Some("zoom".into()), MAX, 100, 50);
        }
    }
    let img = screen()?;
    encode_region_with_step(
        &img,
        workspace,
        Some(region),
        Some("zoom".into()),
        MAX,
        100,
        50,
    )
}

/// Tek bir monitörü KDE `ScreenShot2.CaptureScreen` ile doğrudan yakalar (diğer monitörler hiç çekilmez);
/// başarısız olursa `CaptureWorkspace` + kırpma yoluna düşer.
#[cfg(target_os = "linux")]
pub fn capture_screen(workspace: Region, region: Region, monitor: &str) -> BodyResult<Shot> {
    if let Ok(img) = kwin_screen(monitor) {
        return encode_region(&img, region, None, Some(monitor.to_string()), MAX);
    }
    capture_region(workspace, Some(region), Some(monitor.to_string()))
}

/// Tek ekran yakalamadan birden fazla monitörü ayrı net karelere kırpar (ölü bölge piksellerini çevirmeden).
#[cfg(target_os = "linux")]
pub fn capture_many(workspace: Region, regions: &[(String, Region)]) -> BodyResult<Vec<Shot>> {
    if let [(_, r)] = regions {
        return capture_screen(workspace, *r, &regions[0].0).map(|s| vec![s]);
    }
    if let Ok(raw) = kwin_raw_buf() {
        let limit = if regions.len() == 1 { MAX } else { MULTI_MAX };
        let mut shots = Vec::with_capacity(regions.len());
        for (name, r) in regions {
            let sx = raw.w as f64 / workspace.2.max(1) as f64;
            let sy = raw.h as f64 / workspace.3.max(1) as f64;
            let cx = (((r.0 - workspace.0) as f64 * sx).round().max(0.0) as u32)
                .min(raw.w.saturating_sub(1));
            let cy = (((r.1 - workspace.1) as f64 * sy).round().max(0.0) as u32)
                .min(raw.h.saturating_sub(1));
            let cw = ((r.2 as f64 * sx).round().max(1.0) as u32).min(raw.w - cx);
            let ch = ((r.3 as f64 * sy).round().max(1.0) as u32).min(raw.h - cy);
            let sub = raw_crop_to_rgb(&raw, cx, cy, cw, ch)?;
            shots.push(encode_region(
                &image::DynamicImage::ImageRgb8(sub),
                *r,
                None,
                Some(name.clone()),
                limit,
            )?);
        }
        return Ok(shots);
    }
    let img = screen()?;
    let limit = if regions.len() == 1 { MAX } else { MULTI_MAX };
    regions
        .iter()
        .map(|(name, r)| encode_region(&img, workspace, Some(*r), Some(name.clone()), limit))
        .collect()
}

/// Tüm masaüstünün görüntüsü. Önce KWin'den ham piksel (PNG yok, ~10 kat hızlı), olmazsa masaüstü aracı.
#[cfg(target_os = "linux")]
fn screen() -> BodyResult<image::DynamicImage> {
    match kwin_raw() {
        Ok(img) => return Ok(img),
        Err(e) if std::env::var_os("VYRA_LOG").is_some() => {
            eprintln!("[vyra] KWin görüntüsü yok, araç kullanılıyor: {e}")
        }
        Err(_) => {}
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = dir.path().join("s.png");
    grab(&file)?;
    image::open(&file).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
struct RawFrame {
    buf: Vec<u8>,
    w: u32,
    h: u32,
    stride: u32,
    fmt: u32,
}

/// Kalıcı oturum D-Bus bağlantısı: her karede yeni el sıkışma yapmaz; koparsa otomatik yeniler.
#[cfg(target_os = "linux")]
fn with_kwin_proxy<T>(f: impl Fn(&zbus::blocking::Proxy<'_>) -> BodyResult<T>) -> BodyResult<T> {
    use std::sync::Mutex;
    static CONN: Mutex<Option<zbus::blocking::Connection>> = Mutex::new(None);
    let mut guard = CONN.lock().unwrap_or_else(|e| e.into_inner());
    for attempt in 0..2 {
        if guard.is_none() {
            *guard = Some(zbus::blocking::Connection::session().map_err(|e| e.to_string())?);
        }
        let conn = guard.as_ref().unwrap();
        let proxy = zbus::blocking::Proxy::new(
            conn,
            "org.kde.KWin",
            "/org/kde/KWin/ScreenShot2",
            "org.kde.KWin.ScreenShot2",
        )
        .map_err(|e| e.to_string())?;
        match f(&proxy) {
            Ok(v) => return Ok(v),
            Err(e) if attempt == 0 => {
                *guard = None;
                let _ = e;
            }
            Err(e) => return Err(e),
        }
    }
    Err("KWin ScreenShot2 bağlantısı kurulamadı".into())
}

#[cfg(target_os = "linux")]
fn kwin_call_pipe(
    invoke: impl Fn(
        &zbus::blocking::Proxy<'_>,
        std::collections::HashMap<&str, zbus::zvariant::Value<'_>>,
        zbus::zvariant::Fd<'_>,
    ) -> Result<
        std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        zbus::Error,
    >,
) -> BodyResult<RawFrame> {
    use std::collections::HashMap;
    use std::io::Read;
    use zbus::zvariant::{Fd, Value};
    let (mut rd, wr) = std::os::unix::net::UnixStream::pair().map_err(|e| e.to_string())?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(8 * 1024 * 1024);
        rd.read_to_end(&mut buf).map(|_| buf)
    });
    let meta = with_kwin_proxy(|proxy| {
        let mut opts: HashMap<&str, Value> = HashMap::new();
        opts.insert("include-cursor", false.into());
        invoke(proxy, opts, Fd::from(&wr)).map_err(|e| e.to_string())
    })?;
    drop(wr);
    let get = |k: &str| {
        meta.get(k)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or(format!("KWin yanıtında {k} yok"))
    };
    let (w, h, stride, fmt) = (
        get("width")?,
        get("height")?,
        get("stride")?,
        get("format")?,
    );
    let buf = reader
        .join()
        .map_err(|_| "okuma iş parçacığı düştü")?
        .map_err(|e| e.to_string())?;
    Ok(RawFrame {
        buf,
        w,
        h,
        stride,
        fmt,
    })
}

#[cfg(target_os = "linux")]
fn kwin_raw_buf() -> BodyResult<RawFrame> {
    kwin_call_pipe(|proxy, opts, fd| proxy.call("CaptureWorkspace", &(opts, fd)))
}

#[cfg(target_os = "linux")]
fn kwin_screen(name: &str) -> BodyResult<image::DynamicImage> {
    let raw = kwin_call_pipe(|proxy, opts, fd| proxy.call("CaptureScreen", &(name, opts, fd)))?;
    raw_to_rgb(&raw.buf, raw.w, raw.h, raw.stride, raw.fmt).map(image::DynamicImage::ImageRgb8)
}

#[cfg(target_os = "linux")]
fn kwin_area(region: Region) -> BodyResult<image::DynamicImage> {
    let (x, y, w, h) = (region.0, region.1, region.2 as u32, region.3 as u32);
    let raw = kwin_call_pipe(|proxy, opts, fd| proxy.call("CaptureArea", &(x, y, w, h, opts, fd)))?;
    raw_to_rgb(&raw.buf, raw.w, raw.h, raw.stride, raw.fmt).map(image::DynamicImage::ImageRgb8)
}

/// KWin `ScreenShot2.CaptureWorkspace`: piksel verisi bizim verdiğimiz soketten ham gelir.
#[cfg(target_os = "linux")]
fn kwin_raw() -> BodyResult<image::DynamicImage> {
    let raw = kwin_raw_buf()?;
    raw_to_rgb(&raw.buf, raw.w, raw.h, raw.stride, raw.fmt).map(image::DynamicImage::ImageRgb8)
}

#[cfg(target_os = "linux")]
fn raw_crop_to_rgb(
    raw: &RawFrame,
    cx: u32,
    cy: u32,
    cw: u32,
    ch: u32,
) -> BodyResult<image::RgbImage> {
    let bgr = match raw.fmt {
        4..=6 => true,
        16..=18 => false,
        f => return Err(format!("bilinmeyen görüntü biçimi {f}")),
    };
    if cw == 0
        || ch == 0
        || cx + cw > raw.w
        || cy + ch > raw.h
        || (raw.stride as usize) < raw.w as usize * 4
        || raw.buf.len() < raw.stride as usize * raw.h as usize
    {
        return Err("eksik görüntü verisi".into());
    }
    let stride = raw.stride as usize;
    let x0 = cx as usize * 4;
    let row_bytes = cw as usize * 4;
    let mut out = vec![0u8; cw as usize * ch as usize * 3];
    let out_row = cw as usize * 3;
    for y in 0..ch as usize {
        let src =
            &raw.buf[(cy as usize + y) * stride + x0..(cy as usize + y) * stride + x0 + row_bytes];
        let dst = &mut out[y * out_row..(y + 1) * out_row];
        if bgr {
            for (p, o) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0.iter_mut())
            {
                o[0] = p[2];
                o[1] = p[1];
                o[2] = p[0];
            }
        } else {
            for (p, o) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0.iter_mut())
            {
                o[0] = p[0];
                o[1] = p[1];
                o[2] = p[2];
            }
        }
    }
    image::RgbImage::from_raw(cw, ch, out).ok_or("görüntü boyutu tutmadı".into())
}

/// QImage biçimleri: 4/5/6 (RGB32, ARGB32, ön çarpımlı) bellekte B,G,R,A; 16-18 (RGBX/RGBA8888) R,G,B,A.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn raw_to_rgb(buf: &[u8], w: u32, h: u32, stride: u32, fmt: u32) -> BodyResult<image::RgbImage> {
    let bgr = match fmt {
        4..=6 => true,
        16..=18 => false,
        f => return Err(format!("bilinmeyen görüntü biçimi {f}")),
    };
    if w == 0
        || h == 0
        || (stride as usize) < w as usize * 4
        || buf.len() < stride as usize * h as usize
    {
        return Err("eksik görüntü verisi".into());
    }
    let stride = stride as usize;
    let row_bytes = w as usize * 4;
    let out_row = w as usize * 3;
    let mut out = vec![0u8; w as usize * h as usize * 3];
    for (y, row) in buf.chunks_exact(stride).take(h as usize).enumerate() {
        let src = &row[..row_bytes];
        let dst = &mut out[y * out_row..(y + 1) * out_row];
        if bgr {
            for (p, o) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0.iter_mut())
            {
                o[0] = p[2];
                o[1] = p[1];
                o[2] = p[0];
            }
        } else {
            for (p, o) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0.iter_mut())
            {
                o[0] = p[0];
                o[1] = p[1];
                o[2] = p[2];
            }
        }
    }
    image::RgbImage::from_raw(w, h, out).ok_or("görüntü boyutu tutmadı".into())
}

/// Panelin arkasındaki rengi bulur: monitörün en üst şeridinden, panelin iki yanından ortanca renk.
#[cfg(target_os = "linux")]
pub fn backdrop(
    mon: (i32, i32, i32, i32),
    origin: (i32, i32),
    half: i32,
    top: i32,
) -> BodyResult<([u8; 3], [u8; 3])> {
    let img = screen()?.to_rgb8();
    let bar = if top >= 8 {
        (mon.1 + 2, mon.1 + top - 2)
    } else {
        (mon.1 + 4, mon.1 + 20)
    };
    let content = (mon.1 + top.max(0) + 8, mon.1 + top.max(0) + 44);
    let a = median_strip(&img, mon, origin, half, bar).ok_or("örneklenecek alan yok")?;
    let b = median_strip(&img, mon, origin, half, content).unwrap_or(a);
    Ok((a, b))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn median_strip(
    img: &image::RgbImage,
    mon: (i32, i32, i32, i32),
    origin: (i32, i32),
    half: i32,
    rows: (i32, i32),
) -> Option<[u8; 3]> {
    let cx = mon.0 + mon.2 / 2;
    let mut px = vec![];
    for y in rows.0..rows.1 {
        for x in (cx - half - 140..cx - half - 20).chain(cx + half + 20..cx + half + 140) {
            let (ix, iy) = (x - origin.0, y - origin.1);
            if ix >= 0 && iy >= 0 && (ix as u32) < img.width() && (iy as u32) < img.height() {
                px.push(img.get_pixel(ix as u32, iy as u32).0);
            }
        }
    }
    if px.is_empty() {
        return None;
    }
    let mut out = [0u8; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let mut v: Vec<u8> = px.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        *o = v[v.len() / 2];
    }
    Some(out)
}

#[cfg(target_os = "linux")]
fn grab(file: &std::path::Path) -> BodyResult<()> {
    let mut last = Err(String::new());
    for i in 0..4 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(250 * i));
        }
        last = grab_once(file);
        if last.is_ok() {
            break;
        }
    }
    last
}

#[cfg(target_os = "linux")]
fn grab_once(file: &std::path::Path) -> BodyResult<()> {
    let path = file.to_string_lossy().to_string();
    let mut tried = vec![];
    for (prog, args) in TOOLS {
        let a: Vec<String> = args.iter().map(|x| x.replace("{}", &path)).collect();
        match Command::new(prog).args(&a).output() {
            Ok(o) if o.status.success() && file.exists() => return Ok(()),
            Ok(_) => tried.push(format!("{prog}: başarısız")),
            Err(_) => {}
        }
    }
    Err(format!(
        "ekran görüntüsü alınamadı (spectacle, grim, gnome-screenshot, scrot veya import gerekir){}",
        if tried.is_empty() {
            String::new()
        } else {
            format!(": {}", tried.join(", "))
        }
    ))
}

pub fn encode_region(
    img: &image::DynamicImage,
    ws: (i32, i32, i32, i32),
    region: Option<(i32, i32, i32, i32)>,
    monitor: Option<String>,
    max_dim: u32,
) -> BodyResult<Shot> {
    encode_region_with_step(img, ws, region, monitor, max_dim, 200, 200)
}

pub fn encode_region_with_step(
    img: &image::DynamicImage,
    ws: (i32, i32, i32, i32),
    region: Option<(i32, i32, i32, i32)>,
    monitor: Option<String>,
    max_dim: u32,
    label_step: i32,
    cross_step: i32,
) -> BodyResult<Shot> {
    let cropped;
    let (src, b) = if let Some(r) = region {
        let sx = img.width() as f64 / ws.2.max(1) as f64;
        let sy = img.height() as f64 / ws.3.max(1) as f64;
        let cx =
            (((r.0 - ws.0) as f64 * sx).round().max(0.0) as u32).min(img.width().saturating_sub(1));
        let cy = (((r.1 - ws.1) as f64 * sy).round().max(0.0) as u32)
            .min(img.height().saturating_sub(1));
        let cw = ((r.2 as f64 * sx).round().max(1.0) as u32).min(img.width() - cx);
        let ch = ((r.3 as f64 * sy).round().max(1.0) as u32).min(img.height() - cy);
        cropped = img.crop_imm(cx, cy, cw, ch);
        (&cropped, r)
    } else {
        (img, ws)
    };
    let (w, h) = (src.width(), src.height());
    let long = w.max(h);
    let resized;
    let out_img = if long > max_dim {
        resized = src.resize(max_dim, max_dim, FilterType::Triangle);
        &resized
    } else {
        src
    };
    let mut rgb = out_img.to_rgb8();
    let scale = b.2 as f64 / rgb.width().max(1) as f64;
    draw_ruler(&mut rgb, (b.0, b.1), scale, label_step, cross_step);
    let mut jpeg = vec![];
    let mut enc = JpegEncoder::new_with_quality(&mut jpeg, 80);
    enc.encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(Shot {
        jpeg,
        width: rgb.width(),
        height: rgb.height(),
        origin: (b.0, b.1),
        scale,
        monitor,
    })
}

/// Görüntünün üst ve sol kenarına yüksek okunurluklu (2× glif) gerçek küresel (x, y) koordinat cetveli
/// ve hafif kesişim ızgarası çizer. Model çarpma/ölçek hesabı yapmadan hedef (x, y) koordinatını doğrudan okur.
fn draw_ruler(
    img: &mut image::RgbImage,
    origin: (i32, i32),
    scale: f64,
    label_step: i32,
    cross_step: i32,
) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    if w < 120 || h < 120 || scale <= 0.0 || label_step <= 0 || cross_step <= 0 {
        return;
    }
    let max_gx = origin.0 + (w as f64 * scale) as i32;
    let max_gy = origin.1 + (h as f64 * scale) as i32;
    let first_x = ((origin.0 + label_step - 1).div_euclid(label_step)) * label_step;
    let first_y = ((origin.1 + label_step - 1).div_euclid(label_step)) * label_step;
    let first_cx = ((origin.0 + cross_step - 1).div_euclid(cross_step)) * cross_step;
    let first_cy = ((origin.1 + cross_step - 1).div_euclid(cross_step)) * cross_step;

    let blend = |img: &mut image::RgbImage, x: i32, y: i32, col: [u8; 3], alpha: f32| {
        if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
            return;
        }
        let p = img.get_pixel_mut(x as u32, y as u32);
        for c in 0..3 {
            p.0[c] = (p.0[c] as f32 * (1.0 - alpha) + col[c] as f32 * alpha) as u8;
        }
    };

    // İnce yarı saydam ızgara çizgileri: model yatay/dikey hizalamayı 10 px hata olmadan okur.
    let mut gx = first_x;
    while gx < max_gx {
        let px = ((gx - origin.0) as f64 / scale).round() as i32;
        if px > 54 && px < w - 24 {
            for py in (18..h).step_by(4) {
                blend(img, px, py, [110, 231, 198], 0.14);
            }
            for dy in 0..10 {
                blend(img, px, dy, [110, 231, 198], 0.9);
            }
            draw_label(img, px - 18, 2, &gx.to_string(), 2);
        }
        gx += label_step;
    }
    let mut gy = first_y;
    while gy < max_gy {
        let py = ((gy - origin.1) as f64 / scale).round() as i32;
        if py > 24 && py < h - 18 {
            for px in (50..w).step_by(4) {
                blend(img, px, py, [110, 231, 198], 0.14);
            }
            for dx in 0..10 {
                blend(img, dx, py, [110, 231, 198], 0.9);
            }
            draw_label(img, 3, py - 8, &gy.to_string(), 2);
        }
        gy += label_step;
    }
    // Kesişim artıları (+):
    let mut gy = first_cy;
    while gy < max_gy {
        let py = ((gy - origin.1) as f64 / scale).round() as i32;
        let mut gx = first_cx;
        while gx < max_gx {
            let px = ((gx - origin.0) as f64 / scale).round() as i32;
            if px > 54 && py > 24 && px < w - 10 && py < h - 10 {
                for d in -5..=5 {
                    blend(img, px + d, py, [110, 231, 198], 0.45);
                    blend(img, px, py + d, [110, 231, 198], 0.45);
                }
            }
            gx += cross_step;
        }
        gy += cross_step;
    }
}

/// 4×6 piksel rakam glifleri (dış font bağımlılığı yok, <0.2 ms).
fn glyph(c: char) -> [u8; 6] {
    match c {
        '0' => [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110],
        '1' => [0b0010, 0b0110, 0b0010, 0b0010, 0b0010, 0b0111],
        '2' => [0b0110, 0b1001, 0b0010, 0b0100, 0b1000, 0b1111],
        '3' => [0b1110, 0b0001, 0b0110, 0b0001, 0b0001, 0b1110],
        '4' => [0b1001, 0b1001, 0b1111, 0b0001, 0b0001, 0b0001],
        '5' => [0b1111, 0b1000, 0b1110, 0b0001, 0b0001, 0b1110],
        '6' => [0b0111, 0b1000, 0b1110, 0b1001, 0b1001, 0b0110],
        '7' => [0b1111, 0b0001, 0b0010, 0b0100, 0b0100, 0b0100],
        '8' => [0b0110, 0b1001, 0b0110, 0b1001, 0b1001, 0b0110],
        '9' => [0b0110, 0b1001, 0b0111, 0b0001, 0b0001, 0b1110],
        '-' => [0b0000, 0b0000, 0b1111, 0b0000, 0b0000, 0b0000],
        _ => [0; 6],
    }
}

fn draw_label(img: &mut image::RgbImage, x0: i32, y0: i32, text: &str, mag: i32) {
    let mag = mag.max(1);
    let chars: Vec<char> = text.chars().collect();
    let pad = 2 * mag;
    let bw = (chars.len() as i32) * (5 * mag) + pad * 2 - mag;
    let bh = 6 * mag + pad * 2;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let x0 = x0.clamp(1, (w - bw - 1).max(1));
    let y0 = y0.clamp(1, (h - bh - 1).max(1));
    // Yarı saydam koyu arka plan kutusu: açık ve koyu temada her zaman net okunur.
    for dy in 0..bh {
        for dx in 0..bw {
            let p = img.get_pixel_mut((x0 + dx) as u32, (y0 + dy) as u32);
            for ch in &mut p.0 {
                *ch = (*ch as f32 * 0.16) as u8;
            }
        }
    }
    for (ci, ch) in chars.iter().enumerate() {
        let g = glyph(*ch);
        for (ry, row) in g.iter().enumerate() {
            for rx in 0..4 {
                if (row >> (3 - rx)) & 1 != 0 {
                    for sy in 0..mag {
                        for sx in 0..mag {
                            let px = x0 + pad + (ci as i32) * (5 * mag) + rx * mag + sx;
                            let py = y0 + pad + (ry as i32) * mag + sy;
                            if px >= 0 && py >= 0 && px < w && py < h {
                                img.put_pixel(px as u32, py as u32, image::Rgb([238, 255, 248]));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Ekranın **tolerans payı olan** parmak izi: 32x18 gri küçük resim, her piksel 3 bite indirilip FNV ile
/// özetlenir. Saat/imleç gibi küçük değişimler aynı izi verir; pencere/sayfa değişimi farklı iz verir.
pub fn fingerprint(jpeg: &[u8]) -> Option<u64> {
    fingerprint_in(jpeg, None)
}

/// `rect` (görüntü pikseli: x, y, w, h) verilirse yalnız o bölgenin izi alınır: hedef pencere dışındaki hareketli
/// içerik (video, canlı terminal) ilerleme korumasını kör etmesin.
pub fn fingerprint_in(jpeg: &[u8], rect: Option<(u32, u32, u32, u32)>) -> Option<u64> {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let mut luma = img.to_luma8();
    if let Some((x, y, w, h)) = rect {
        luma = image::imageops::crop_imm(&luma, x, y, w, h).to_image();
    }
    let g = image::imageops::resize(&luma, 32, 18, FilterType::Triangle);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in g.pixels() {
        h = (h ^ u64::from(p.0[0] >> 5)).wrapping_mul(0x0100_0000_01b3);
    }
    Some(h)
}

/// Küresel piksel cinsinden pencere (x, y, w, h) kutusunu görüntü pikseline çevirir (`origin`: görüntünün küresel
/// sol-üstü, `scale`: görüntü pikseli başına küresel piksel). Görüntüyle yeterince kesişmiyorsa `None`.
pub fn window_rect_in_shot(
    win: (i32, i32, i32, i32),
    origin: (i32, i32),
    scale: f64,
    img: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    if scale <= 0.0 {
        return None;
    }
    let to_img = |v: i32, o: i32| ((v - o) as f64 / scale).round() as i64;
    let (x0, y0) = (to_img(win.0, origin.0), to_img(win.1, origin.1));
    let (x1, y1) = (
        to_img(win.0 + win.2, origin.0),
        to_img(win.1 + win.3, origin.1),
    );
    let (x0, y0) = (x0.clamp(0, img.0 as i64), y0.clamp(0, img.1 as i64));
    let (x1, y1) = (x1.clamp(0, img.0 as i64), y1.clamp(0, img.1 as i64));
    let (w, h) = (x1 - x0, y1 - y0);
    (w >= 64 && h >= 64).then_some((x0 as u32, y0 as u32, w as u32, h as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arka_renk_panelin_yanlarindan_ortanca() {
        let mut img = image::RgbImage::from_pixel(1920, 1080, image::Rgb([120, 118, 125]));
        for x in 730..1190 {
            for y in 0..40 {
                img.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        for x in 600..620 {
            img.put_pixel(x, 10, image::Rgb([255, 255, 255]));
        }
        assert_eq!(
            median_strip(&img, (0, 0, 1920, 1080), (0, 0), 230, (4, 20)),
            Some([120, 118, 125])
        );
        assert_eq!(
            median_strip(&img, (5000, 0, 1920, 1080), (0, 0), 230, (4, 20)),
            None
        );
    }

    #[test]
    fn ham_kwin_pikselleri_cevrilir() {
        let buf = [1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 0];
        assert_eq!(
            raw_to_rgb(&buf, 2, 1, 12, 5).unwrap().into_raw(),
            vec![3, 2, 1, 6, 5, 4]
        );
        assert_eq!(
            raw_to_rgb(&buf, 2, 1, 12, 17).unwrap().into_raw(),
            vec![1, 2, 3, 4, 5, 6]
        );
        assert!(raw_to_rgb(&buf[..4], 2, 1, 12, 5).is_err(), "kısa veri");
        assert!(raw_to_rgb(&buf, 2, 1, 12, 99).is_err(), "bilinmeyen biçim");
    }

    #[test]
    fn buyuk_goruntu_kuculur_ve_monitore_kirpilir() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            3000,
            1920,
            image::Rgb([10, 20, 30]),
        ));
        let full = encode_region(&img, (0, 0, 3000, 1920), None, None, MAX).unwrap();
        assert_eq!(full.width, 1280);
        assert!((full.scale - 3000.0 / 1280.0).abs() < 1e-9);
        assert_eq!(&full.jpeg[..2], &[0xFF, 0xD8]);

        // Sağ monitör DP-2 (1080, 0, 1920x1080): kırpılınca yüksek çözünürlük ve doğru origin!
        let dp2 = encode_region(
            &img,
            (0, 0, 3000, 1920),
            Some((1080, 0, 1920, 1080)),
            Some("DP-2".into()),
            MAX,
        )
        .unwrap();
        assert_eq!(dp2.origin, (1080, 0));
        assert_eq!(dp2.width, 1280);
        assert_eq!(dp2.height, 720);
        assert!((dp2.scale - 1920.0 / 1280.0).abs() < 1e-9);
        assert_eq!(dp2.monitor.as_deref(), Some("DP-2"));
    }

    #[test]
    fn parmak_izi_kucuk_gurultuye_dayanikli_buyuk_degisime_duyarli() {
        let enc = |f: &dyn Fn(u32, u32) -> u8| {
            let img = image::GrayImage::from_fn(320, 180, |x, y| image::Luma([f(x, y)]));
            let mut out = Vec::new();
            JpegEncoder::new_with_quality(&mut out, 80)
                .encode_image(&image::DynamicImage::ImageLuma8(img))
                .unwrap();
            out
        };
        let a = enc(&|x, _| if x < 160 { 40 } else { 200 });
        let a2 = enc(&|x, y| if x < 160 { 40 } else { 200 } + u8::from(x == 3 && y == 3));
        let b = enc(&|_, y| if y < 90 { 40 } else { 200 });
        assert_eq!(
            fingerprint(&a),
            fingerprint(&a2),
            "tek piksel farkı aynı iz"
        );
        assert_ne!(
            fingerprint(&a),
            fingerprint(&b),
            "yerleşim değişince iz değişir"
        );
        assert_eq!(fingerprint(b"jpeg degil"), None);
    }

    #[test]
    fn pencere_kutusu_goruntu_pikseline_cevrilir_ve_kirpilir() {
        // 1920x1080 monitör, küresel (1080,0)'dan başlıyor, görüntü yarı ölçekli (scale=2).
        let r = window_rect_in_shot((1080 + 200, 100, 800, 600), (1080, 0), 2.0, (960, 540));
        assert_eq!(r, Some((100, 50, 400, 300)));
        // Görüntü dışına taşan kısım kırpılır.
        let r = window_rect_in_shot((1080 + 1600, 800, 800, 600), (1080, 0), 2.0, (960, 540));
        assert_eq!(r, Some((800, 400, 160, 140)));
        // Başka monitördeki ya da çok küçük pencere: bölge yok (tüm görüntü kullanılır).
        assert_eq!(
            window_rect_in_shot((0, 0, 500, 500), (1080, 0), 2.0, (960, 540)),
            None
        );
        assert_eq!(
            window_rect_in_shot((1080, 0, 40, 40), (1080, 0), 2.0, (960, 540)),
            None
        );
        assert_eq!(
            window_rect_in_shot((1080, 0, 500, 500), (1080, 0), 0.0, (960, 540)),
            None
        );
    }

    #[test]
    fn bolgesel_parmak_izi_bolge_disindaki_hareketi_gormez() {
        let enc = |f: &dyn Fn(u32, u32) -> u8| {
            let img = image::GrayImage::from_fn(320, 180, |x, y| image::Luma([f(x, y)]));
            let mut out = Vec::new();
            JpegEncoder::new_with_quality(&mut out, 90)
                .encode_image(&image::DynamicImage::ImageLuma8(img))
                .unwrap();
            out
        };
        let sol = |x: u32| if x < 160 { 40u8 } else { 200u8 };
        let a = enc(&|x, y| {
            if x >= 160 {
                200 - (y / 20) as u8 * 20
            } else {
                sol(x)
            }
        });
        let b = enc(&|x, _| sol(x)); // yalnız sağ yarı farklı
        let region = Some((0, 0, 150, 180)); // sol yarı
        assert_eq!(fingerprint_in(&a, region), fingerprint_in(&b, region));
        assert_ne!(
            fingerprint(&a),
            fingerprint(&b),
            "tüm görüntüde fark görünür"
        );
    }
}
