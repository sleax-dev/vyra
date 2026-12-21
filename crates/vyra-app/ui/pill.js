const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const txt = $("txt"), label = $("label"), reply = $("reply"), cv = $("cv"), hint = $("hint");
const st = { voice: false, muted: false, working: false, ask: null, speech: false, text: "", err: false, open: false, seen: false, wake: 0 };
/* Ses modunda konuşma yokken panel çentiğe küçülür; konuşma, üzerine gelme ya da yeni açılış onu büyütür. */
const awake = () => st.speech || hovering || st.open || Date.now() < st.wake;
let sleepT;
function wake(ms = 4000) { st.wake = Date.now() + ms; clearTimeout(sleepT); sleepT = setTimeout(render, ms + 20); }
const pill = $("pill");
let lastEsc = 0, clearT;

function setIcon(btn, id) { btn.querySelector("use").setAttribute("href", "#" + id); }

/* Görünüm: çalışıyor > dinliyor > açık (üzerine gelindi, yazılıyor, yanıt var) > boşta çentik. */
function mode() {
  if (st.ask) return "ask";   // onay kartı her şeyin önünde: kullanıcı kararı bekleniyor
  if (st.working) return "work";
  const reply = st.text && (!st.seen || hovering);
  if (st.voice) return awake() || reply ? "live" : "idle";
  return st.open || reply || txt.value || document.activeElement === txt ? "field" : "idle";
}
let lastMode = "";
function render() {
  const m = mode(), live = m === "live";
  for (const v of ["idle", "field", "live", "work", "ask"]) $(v).hidden = v !== m;
  if (m !== lastMode && lastMode) { pill.classList.remove("bump"); void pill.offsetWidth; if (m === "work") pill.classList.add("bump"); setTimeout(() => pill.classList.remove("bump"), 320); }
  lastMode = m;
  document.body.classList.toggle("speech", st.speech && !st.muted);
  document.body.classList.toggle("muted", st.voice && st.muted);
  document.body.classList.toggle("mic-off", !st.voice);
  document.body.classList.toggle("error", st.err);
  $("iname").textContent = st.voice && st.muted ? "Sessiz" : "Vyra";
  hint.textContent = st.recover ? "Mikrofon yeniden bağlanıyor…" : st.muted ? "Sessiz" : st.speech ? "Duyuyorum" : "Dinliyorum";
  $("mute").setAttribute("aria-pressed", st.muted);
  setIcon($("mute"), st.muted ? "i-mic-off" : "i-mic");
  const showReply = m !== "work" && st.text && (!st.seen || hovering);
  if (showReply) paintReply(st.text); else clearReply();
  reply.classList.toggle("open", !!showReply);
  fit();
  $("ear").hidden = !(m === "work" && st.voice && !st.muted);
  if (st.voice) loop();
}

/* Yanıt metni: satır sonları paragraf olur, **kalın** ve `kod` desteklenir (DOM ile kurulur, HTML yorumlanmaz). */
let painted = "", clearR;
function paintReply(t) {
  clearTimeout(clearR);
  if (t === painted) return;
  painted = t;
  const rt = document.createElement("div");
  rt.className = "rt";
  let i = 0;
  const word = (el, w) => { el.className = "w"; el.textContent = w; el.style.setProperty("--d", Math.min(i++ * 14, 700) + "ms"); return el; };
  t.split(/\n+/).filter((l) => l.trim()).forEach((raw) => {
    const p = document.createElement("p");
    let line = raw.trim();
    const item = line.match(/^([-*•]|\d+[.)])\s+(.*)$/);   // madde imi: simge ayrı çizilir, metin hizalı kalır
    if (item) { line = item[2]; p.className = "li"; p.dataset.m = /^\d/.test(item[1]) ? item[1] : "•"; }
    else if (/^#{1,3}\s/.test(line)) { line = "**" + line.replace(/^#+\s+/, "").replace(/\*\*/g, "") + "**"; }
    line.split(/(\*\*[^*]+\*\*|`[^`]+`)/).forEach((seg) => {
      if (!seg) return;
      if (seg.startsWith("`") && seg.endsWith("`") && seg.length > 2) { p.append(word(document.createElement("code"), seg.slice(1, -1))); return; }
      const bold = seg.startsWith("**") && seg.endsWith("**") && seg.length > 4;
      (bold ? seg.slice(2, -2) : seg).split(/(\s+)/).forEach((w) => {
        if (!w) return;
        if (/^\s+$/.test(w)) p.append(" ");
        else p.append(word(document.createElement(bold ? "strong" : "span"), w));
      });
    });
    rt.append(p);
  });
  const bar = document.createElement("div");
  bar.className = "rbar";
  const cp = document.createElement("button");
  cp.type = "button";
  cp.className = "rcopy";
  cp.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg><span>Kopyala</span>';
  cp.onclick = async (e) => {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(t);
      cp.querySelector("span").textContent = "Kopyalandı";
      cp.classList.add("ok");
      setTimeout(() => { cp.querySelector("span").textContent = "Kopyala"; cp.classList.remove("ok"); }, 1300);
    } catch {}
  };
  const dm = document.createElement("button");
  dm.type = "button";
  dm.className = "rdismiss";
  dm.setAttribute("aria-label", "Yanıtı kapat");
  dm.textContent = "×";
  dm.onclick = (e) => {
    e.stopPropagation();
    clearTimeout(clearT);
    st.seen = true;
    st.err = false;
    hovering = false;
    st.open = false;
    render();
  };
  bar.append(cp, dm);
  reply.replaceChildren(rt, bar);
  rt.addEventListener("scroll", edge, { passive: true });
  requestAnimationFrame(edge);
}
/* Kaydırılabilir yanıtta üst/alt kenar solar: kesik satır sert bitmesin. */
function edge() {
  const rt = reply.querySelector(".rt");
  if (!rt) return;
  rt.classList.toggle("more-below", rt.scrollTop + rt.clientHeight < rt.scrollHeight - 2);
  rt.classList.toggle("more-above", rt.scrollTop > 2);
}
function clearReply() {
  if (!painted) return;
  clearTimeout(clearR);
  clearR = setTimeout(() => { if (!reply.classList.contains("open")) { reply.replaceChildren(); painted = ""; } }, 450);
}

/* Ada boyutu: görünüme göre genişlik, yanıt varsa yükseklik. Pencere büyürken hemen, küçülürken animasyon bitince boyutlanır. */
const WIDTH = { idle: 132, field: 420, live: 340, work: 340, ask: 420 };
let notchH = 0;
/* macOS çentiği ({w, h} mantıksal piksel): boşta ada çentiğin ölçüsünde, yazılar çentiğin altına iner. */
listen("pill-notch", ({ payload }) => {
  const n = payload && payload.w > 0 ? payload : null;
  document.body.classList.toggle("notch", !!n);
  if (n) { WIDTH.idle = Math.round(n.w); notchH = Math.round(n.h); }
  render(); shade();
});
let curH = 0, fitT;
function fit() {
  cancelAnimationFrame(fitT);
  fitT = requestAnimationFrame(() => {
    const m = mode(), row = m === "idle" ? 34 : 48;
    const rt = reply.querySelector(".rt");
    const rbar = reply.querySelector(".rbar");
    const open = reply.classList.contains("open") && rt;
    const body = open ? Math.min(rt.scrollHeight, 232) + (rbar ? rbar.offsetHeight : 33) : 0;
    // Çentikte: boşta yalnız çentik kadar; açıkken içerik çentiğin (kameranın) altından başlar.
    const top = notchH && m !== "idle" ? notchH : 0;
    const h = notchH && m === "idle" ? notchH : top + row + body;
    pill.style.setProperty("--nt", top + "px");
    pill.style.setProperty("--row", row + "px");
    pill.style.setProperty("--w", (open ? 420 : WIDTH[m]) + "px");
    pill.style.setProperty("--h", h + "px");
    pill.style.setProperty("--r", (open ? 22 : Math.min(h / 2, 20)) + "px");
    track();
    const want = h + 24;
    if (want === curH) return;
    const apply = () => { curH = want; invoke("fit_pill", { height: want }); };
    if (want > curH) apply(); else setTimeout(() => { if (curH !== want && mode() === m) apply(); }, 640);
  });
}

function show(text, err = false) {
  clearTimeout(clearT);
  st.text = text || "";
  st.err = err;
  st.seen = false;
  arm();
}
/* Yanıt kısa süre görünür (kısa ~3 sn, uzun en çok 7,5 sn); üzerindeyken kapanmaz, üzerine gelince geri gelir. */
function arm() {
  clearTimeout(clearT);
  if (!st.text || st.seen || hovering) return;
  const dur = st.err ? 5000 : Math.min(7500, 2600 + st.text.length * 24);
  clearT = setTimeout(() => { st.seen = true; st.err = false; render(); }, dur);
}
let hovering = false, hoverT, lastAct = Date.now();
pill.addEventListener("pointerenter", () => {
  hovering = true; clearTimeout(clearT); clearTimeout(hoverT);
  hoverT = setTimeout(() => { if (!st.open) { st.open = true; render(); } }, 90);
});
function leave() {
  hovering = false; clearTimeout(hoverT); arm();
  lastAct = Math.min(lastAct, Date.now() - 3500); // fareyle ayrılınca ~1,5 sn sonra küçül (klavyeyle açılınca 5 sn)
  hoverT = setTimeout(() => { if (document.activeElement !== txt && !txt.value) { st.open = false; render(); } }, 220);
}
pill.addEventListener("pointerleave", leave);
/* `pointerleave` her zaman gelmez: imleç panelden çıkınca "üstünde" sanılıp açık kalmasın diye gerçek konumla doğrulanır. */
setInterval(async () => {
  if (!hovering) return;
  const over = await invoke("pointer_over_pill").catch(() => null);
  if (over === false) leave();
}, 400);
txt.addEventListener("blur", () => { if (!hovering && !txt.value) { st.open = false; render(); } });

/* Boşta kalan açık alan geri küçülür: üstünde değilsek, yazı yoksa ve bir süredir dokunulmadıysa (klavyeyle
   açıldıysa yazmaya başlamak için 5 sn tanınır). Alan odaktayken imleç çekilince ya da pencere odağı gidince de
   (blur her zaman gelmeyebilir) açık kalmaz. */
const touch = () => { lastAct = Date.now(); };
for (const ev of ["keydown", "input", "pointermove", "pointerenter", "pointerleave"]) pill.addEventListener(ev, touch);
txt.addEventListener("focus", touch);
function collapse() {
  if (hovering || txt.value || st.ask || st.working) return;
  if (!st.open && document.activeElement !== txt) return;
  st.open = false; txt.blur(); render();
}
window.addEventListener("blur", () => setTimeout(collapse, 150));
setInterval(() => { if (Date.now() - lastAct > 5000) collapse(); }, 1000);

/* canlı dalga formu: mikrofon seviyesinin kayan geçmişi */
const N = 48, hist = new Array(N).fill(0);
let level = 0, raf = 0;
function loop() {
  if (raf) return;
  const g = cv.getContext("2d");
  const dpr = devicePixelRatio || 1;
  const step = () => {
    raf = 0;
    if (!st.voice) return;
    if (st.working) { ear(); raf = requestAnimationFrame(step); return; }
    const w = cv.clientWidth, h = cv.clientHeight;
    if (cv.width !== w * dpr) { cv.width = w * dpr; cv.height = h * dpr; }
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    hist.push(st.muted ? 0 : level); hist.shift();
    level *= 0.82;
    const gap = w / N, bw = Math.max(2, gap * 0.5);
    const cs = getComputedStyle(document.body);
    g.fillStyle = cs.getPropertyValue(st.muted ? "--dim2" : st.speech ? "--accent" : "--fg").trim();
    hist.forEach((v, i) => {
      const bh = Math.max(3, Math.min(h - 4, v * h * 1.3));
      g.beginPath();
      g.roundRect(i * gap + (gap - bw) / 2, (h - bh) / 2, bw, bh, bw / 2);
      g.globalAlpha = 0.35 + 0.65 * (i / N);
      g.fill();
    });
    g.globalAlpha = 1;
    raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
}

/* Çalışırken dinleme göstergesi: son seviyelerden beş çubuk. */
const earBars = [...document.querySelectorAll("#ear i")];
let earT = 0;
function ear() {
  const now = performance.now();
  if (now - earT < 50) return;
  earT = now;
  hist.push(st.muted ? 0 : level); hist.shift();
  level *= 0.82;
  earBars.forEach((b, i) => { b.style.transform = `scaleY(${Math.max(0.18, Math.min(1, hist[N - 1 - i * 2] * 2.2))})`; });
}

/* Odak yalnız kullanıcı panele dokununca yazı alanına gelir; yanıt geldiğinde başka uygulamada yazarken klavye çalınmaz. */
pill.addEventListener("pointerdown", (e) => {
  if (e.target.closest("button, input, #reply")) return;
  if (mode() === "idle" || mode() === "field") { st.open = true; touch(); render(); setTimeout(() => txt.focus(), 0); }
});
/* Ctrl+Space ile açılınca yazı alanı hazır olsun. */
listen("pill-focus", () => { st.open = true; touch(); render(); setTimeout(() => txt.focus(), 0); });
pill.addEventListener("submit", async (e) => {
  e.preventDefault();
  const t = txt.value.trim();
  if (!t) return;
  txt.value = "";
  show("");
  try { await invoke("send_text", { text: t }); } catch (err) { show(String(err), true); render(); }
});
const voiceOn = async () => { try { await invoke("voice_start"); } catch (err) { show(String(err), true); render(); } };
const voiceOff = () => invoke("voice_stop");
const toggleVoice = () => (st.voice ? voiceOff() : voiceOn());
$("mic").onclick = voiceOn;
$("wave").onclick = voiceOff;
$("kbd").onclick = voiceOff;
$("mute").onclick = () => invoke("voice_mute", { on: !st.muted });
$("stop").onclick = () => invoke("stop");
/* Onay kartı: model değil kullanıcı karar verir; onay ancak fiziksel fare tıklamasıyla geçer (arka uç doğrular). */
const ASK = {
  poweroff: "Bilgisayar kapatılsın mı?",
  reboot: "Bilgisayar yeniden başlatılsın mı?",
  permanent_delete: "Kalıcı silme onaylansın mı?",
  admin_command: "Yönetici komutu onaylansın mı?",
  destructive_command: "Yıkıcı komut onaylansın mı?",
};
let askT;
listen("confirm-ask", ({ payload }) => {
  st.ask = payload;
  const base = ASK[payload.action] || "İşlem onaylansın mı?";
  $("asktxt").textContent = payload.detail ? `${base} (${payload.detail})` : base;
  clearTimeout(askT); askT = setTimeout(() => { st.ask = null; render(); }, payload.secs * 1000);
  render();
});
listen("confirm-clear", () => { clearTimeout(askT); st.ask = null; render(); });
async function answer(approve) {
  if (!st.ask) return;
  try { await invoke("confirm_answer", { id: st.ask.id, approve }); }
  catch (err) { if (approve) { show(String(err), true); } st.ask = approve ? st.ask : null; }
  render();
}
$("allow").onclick = (e) => { if (e.detail === 0) return; answer(true); };   // klavye/programatik etkinleştirme (detail=0) onaylamaz
$("deny").onclick = () => answer(false);
$("close").onclick = () => invoke("hide_pill");

addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const now = Date.now();
    if (now - lastEsc < 1000) { invoke("stop"); if (st.voice) voiceOff(); }
    lastEsc = now;
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "d") { e.preventDefault(); toggleVoice(); }
});

/* Durum fiili değişince harfler tek tek döner, sonra üstünden ışık geçer. */
let labelT;
function setLabel(t) {
  if (label.dataset.t === t) return;
  label.dataset.t = t;
  clearTimeout(labelT);
  label.classList.add("flipping");
  label.replaceChildren(...[...t].slice(0, 28).map((ch, i) => {
    const s = document.createElement("span");
    s.className = "flap"; s.textContent = ch; s.style.setProperty("--i", Math.min(i, 14));
    return s;
  }));
  labelT = setTimeout(() => { label.textContent = t; label.classList.remove("flipping"); }, 450 + Math.min(t.length, 14) * 26);
}

/* Gövde rengi: arkadaki üst çubuğun/masaüstünün rengi. Parlak zeminde koyu yazı. */
/* Panelin o anki biçimi her karede bildirilir (biçim durunca durur): cam bulanıklığı (varsa) ve tıklama bölgesi
   bu biçimi izler; pencerenin saydam kısmı altındaki uygulamanın tıklamasını yutmaz. */
let glass = false, trackUntil = 0, lastShape = "";
function track() {
  const go = !trackUntil || performance.now() > trackUntil;
  trackUntil = performance.now() + 900;
  if (!go) return;
  const step = () => {
    const b = pill.getBoundingClientRect(), r = parseFloat(getComputedStyle(pill).borderBottomLeftRadius) || 0;
    const k = [b.left, b.top, b.width, b.height, r].map((v) => Math.round(v)).join(",");
    if (k !== lastShape) { lastShape = k; invoke("pill_shape", { x: b.left, y: b.top, w: b.width, h: b.height, r }); }
    if (performance.now() < trackUntil) requestAnimationFrame(step); else trackUntil = 0;
  };
  requestAnimationFrame(step);
}
listen("pill-glass", ({ payload }) => { glass = !!payload; document.body.classList.toggle("glass", glass); lastShape = ""; trackUntil = 0; track(); shade(); });

/* Yazı rengi gövdenin gerçek görünen rengine göre: opakta çubuk rengi, camda çubuk rengi ile arkadaki
   içeriğin karışımı (beyaz sayfa üstünde cam açılır, koyu yazı gerekir). Göreli parlaklık (WCAG). */
let tint = [44, 44, 49], under = null;
const lum = (c) => c.map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; })
  .reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
function shade() {
  if (document.body.classList.contains("notch")) { document.body.classList.remove("light"); return; }
  const a = 0.55;
  const seen = glass && under ? tint.map((v, i) => v * a + under[i] * (1 - a)) : tint;
  document.body.classList.toggle("light", lum(seen) > 0.3);
}
listen("pill-tint", ({ payload: { r, g, b, under: u } }) => {
  tint = [r, g, b]; under = u || null;
  document.documentElement.style.setProperty("--tint", `${r},${g},${b}`);
  document.documentElement.style.setProperty("--bg", `rgb(${r},${g},${b})`);
  shade();
});

listen("voice-state", (e) => {
  st.voice = e.payload.on; st.muted = e.payload.muted;
  if (!st.voice) { st.speech = false; level = 0; hist.fill(0); } else wake();
  st.recover = e.payload.why === "recovering";
  if (e.payload.why === "idle") show("Uzun süre ses gelmedi, mikrofonu kapattım.");
  if (e.payload.why === "lost") show("Mikrofon bağlantısı koptu ve yeniden bağlanamadı. Mikrofonu takıp sesi yeniden başlat.", true);
  render();
});
listen("mic-level", (e) => { level = Math.max(level, e.payload); });
listen("voice-wake", (e) => {
  st.working = false;
  st.err = false;
  show("");
  wake(Number(e.payload) || 15000);
  render();
});
/* Devam dinleme penceresi: Rust ENGAGED süresiyle eşzamanlı daralan ince vurgu çizgisi.
   Kullanıcı aktif konuşmaya başladıysa cümle bitene dek çizgi ve panel yarıda kapanmaz. */
let fbarT, fbarEnd = 0;
function runFbar(ms) {
  const bar = $("fbar"), fill = bar?.firstElementChild;
  if (!bar || !fill) return;
  clearTimeout(fbarT);
  if (ms <= 0) {
    fbarEnd = 0;
    bar.classList.remove("on");
    fill.style.transition = "none";
    fill.style.transform = "scaleX(0)";
    return;
  }
  fbarEnd = Date.now() + ms;
  fill.style.transition = "none";
  fill.style.transform = "scaleX(1)";
  bar.classList.add("on");
  void fill.offsetWidth;
  fill.style.transition = `transform ${ms}ms linear`;
  fill.style.transform = "scaleX(0)";
  fbarT = setTimeout(() => { if (!st.speech) bar.classList.remove("on"); }, ms + 40);
}
listen("followup-window", (e) => {
  const ms = Number(e.payload) || 0;
  runFbar(ms);
  if (ms > 0) { wake(ms); render(); }
});
listen("speech", (e) => {
  st.speech = e.payload;
  const bar = $("fbar"), fill = bar?.firstElementChild;
  if (e.payload) {
    // Kullanıcı aktif konuşuyor: panel ve çizgi cümle bitene dek yarıda kapanmasın!
    clearTimeout(sleepT);
    clearTimeout(fbarT);
    if (bar && fill && bar.classList.contains("on")) {
      const rem = Math.max(0.18, (fbarEnd - Date.now()) / 10000);
      fill.style.transition = "none";
      fill.style.transform = `scaleX(${Math.min(1, rem)})`;
    }
  } else {
    wake(2500);
    if (bar && bar.classList.contains("on") && Date.now() >= fbarEnd) {
      bar.classList.remove("on");
    }
  }
  render();
});
listen("pill-ignore", () => {
  st.working = false;
  render();
});
listen("pill-state", (e) => {
  const { state, label: text } = e.payload;
  st.working = state === "working";
  if (st.working) { setLabel(text || "Çalışıyor"); show(""); }
  else show(text, state === "error");
  render();
});
render();
