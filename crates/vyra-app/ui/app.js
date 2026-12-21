const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (s, r = document) => r.querySelector(s);
const SETTINGS = document.body.dataset.mode === "settings";
const on = (sel, fn) => { const e = $(sel); if (e) e.onclick = fn; };
const dirty = () => document.dispatchEvent(new Event("vyra-dirty"));
const steps = [...document.querySelectorAll(".step")];
const LAST = steps.length - 1;
const icons = { claude: "claude-color", antigravity: "antigravity-color", gemini: "geminicli-color", qwen: "qwen-color", goose: "goose", opencode: "opencode" };
const state = { step: 0, client: null, clientName: "", model: null, ready: false };
let cfg = {};

on("#back", () => go(state.step - 1));
on("#next", () => go(state.step + 1));
on("[data-next]", () => go(1));
on("#doneBack", () => go(LAST - 1));

/* ---- Appearance (accent, light/dark, EN/TR) ---- */
function bindAppearanceControls() {
  document.querySelectorAll(".swatch").forEach((b) => {
    if (b.dataset.bound) return;
    b.dataset.bound = "1";
    b.onclick = async () => {
      const accent = b.dataset.accent || "mono";
      window.VYRA_THEME?.apply(accent);
      try {
        await invoke("set_accent", { accent });
        cfg.accent = accent;
        const mn = $("#monitorNote");
        if (mn) mn.textContent = T("screen.accentSaved");
      } catch {}
    };
  });

  document.querySelectorAll("[data-theme-btn]").forEach((b) => {
    if (b.dataset.bound) return;
    b.dataset.bound = "1";
    b.onclick = async () => {
      const theme = b.dataset.themeBtn === "light" ? "light" : "dark";
      window.VYRA_THEME?.setMode(theme);
      try {
        await invoke("set_theme", { theme });
        cfg.theme = theme;
      } catch {}
    };
  });

  document.querySelectorAll("[data-lang-btn]").forEach((b) => {
    if (b.dataset.bound) return;
    b.dataset.bound = "1";
    b.onclick = async () => {
      const uiLang = b.dataset.langBtn === "tr" ? "tr" : "en";
      window.VYRA_I18N?.set(uiLang);
      try {
        await invoke("set_ui_lang", { uiLang });
        cfg.ui_lang = uiLang;
      } catch {}
    };
  });
}
bindAppearanceControls();

document.querySelectorAll("#stepper [data-jump]").forEach((b) => {
  b.onclick = () => {
    const target = Number(b.dataset.jump);
    if (target <= state.step || state.client) go(target);
  };
});

document.addEventListener("vyra-lang", () => {
  if (!SETTINGS) {
    if (state.step === 1) loadClients();
    else if (state.step === 2) loadTiers();
    else if (state.step === 3) loadProjects();
    else if (state.step === 4) loadPerms();
    else if (state.step === 5) loadVoice();
    else if (state.step === LAST) summary();
  }
});

/* ---- Custom dropdown ---- */
const dd = (() => {
  let cur = null;
  const label = (o) => o.text.split(" · ")[0];
  const note = (o) => o.text.split(" · ").slice(1).join(" · ");
  const img = (o, cls) => { if (!o.dataset.icon) return null; const i = new Image(); i.alt = ""; i.className = cls; i.src = `icons/${o.dataset.icon}.svg`; return i; };
  function close() { if (cur) { cur.close(); cur = null; } }
  document.addEventListener("pointerdown", (e) => { if (cur && !e.target.closest(".menu, .ddb")) close(); }, true);
  addEventListener("blur", close);
  function enhance(sel) {
    if (sel._dd) return sel._dd();
    const wrap = document.createElement("div");
    wrap.className = "dd";
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "ddb";
    btn.setAttribute("aria-haspopup", "listbox");
    btn.setAttribute("aria-expanded", "false");
    if (sel.getAttribute("aria-label")) btn.setAttribute("aria-label", sel.getAttribute("aria-label"));
    btn.innerHTML = '<span class="lab"></span><svg class="chev" viewBox="0 0 10 6" aria-hidden="true"><path d="M1 1l4 4 4-4"/></svg>';
    const lab = btn.firstChild;
    wrap.append(btn);
    sel.hidden = true;
    sel.after(wrap);
    const sync = () => {
      const o = sel.selectedOptions[0];
      lab.replaceChildren(...[o && img(o, "mi sm"), o ? label(o) : ""].filter(Boolean));
    };
    function open() {
      close();
      const menu = document.createElement("div");
      menu.className = "menu";
      menu.setAttribute("role", "listbox");
      let act = Math.max(0, sel.selectedIndex);
      const items = [...sel.options].map((o, i) => {
        const it = document.createElement("div");
        it.className = "opt";
        it.setAttribute("role", "option");
        it.setAttribute("aria-selected", i === sel.selectedIndex);
        const ic = img(o, "mi");
        const tx = document.createElement("div");
        tx.className = "mt";
        tx.innerHTML = '<div class="t"><b></b></div><span></span>';
        tx.querySelector("b").textContent = label(o);
        if (o.dataset.badge) { const c = document.createElement("code"); c.textContent = o.dataset.badge; tx.firstChild.append(c); }
        const n = note(o);
        if (n) tx.lastChild.textContent = n; else tx.lastChild.remove();
        if (ic) it.append(ic);
        it.append(tx);
        it.onpointermove = () => mark(i);
        it.onclick = () => choose(i);
        menu.append(it);
        return it;
      });
      const mark = (i) => { act = i; items.forEach((el, k) => el.classList.toggle("act", k === i)); items[i]?.scrollIntoView({ block: "nearest" }); };
      const choose = (i) => {
        sel.selectedIndex = i;
        sel.dispatchEvent(new Event("change", { bubbles: true }));
        sync(); close(); btn.focus();
      };
      $("#win").append(menu);
      const r = btn.getBoundingClientRect(), w = Math.max(r.width, 230);
      menu.style.minWidth = w + "px";
      const mh = menu.offsetHeight, below = innerHeight - r.bottom - 12, up = below < Math.min(mh, 200) && r.top > below;
      const right = r.left + menu.offsetWidth > innerWidth - 16;
      menu.style.left = Math.max(12, right ? r.right - menu.offsetWidth : r.left) + "px";
      menu.style.top = (up ? Math.max(12, r.top - 6 - mh) : r.bottom + 6) + "px";
      menu.style.maxHeight = Math.max(120, up ? r.top - 18 : below) + "px";
      menu.style.setProperty("--o", `${right ? "right" : "left"} ${up ? "bottom" : "top"}`);
      btn.setAttribute("aria-expanded", "true");
      mark(act);
      const key = (e) => {
        if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); btn.focus(); }
        else if (e.key === "ArrowDown") { e.preventDefault(); mark(Math.min(items.length - 1, act + 1)); }
        else if (e.key === "ArrowUp") { e.preventDefault(); mark(Math.max(0, act - 1)); }
        else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); choose(act); }
        else if (e.key === "Tab") close();
        else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
          e.preventDefault();
          clearTimeout(typeT); typed += e.key.toLocaleLowerCase(); typeT = setTimeout(() => (typed = ""), 800);
          const opts = [...sel.options];
          const hay = (o) => o.dataset.search || o.text.toLocaleLowerCase();
          let i = opts.findIndex((o) => hay(o).split(" ").some((w) => w.startsWith(typed)));
          if (i < 0) i = opts.findIndex((o) => hay(o).includes(typed));
          if (i >= 0) mark(i);
        }
      };
      let typed = "", typeT = 0;
      document.addEventListener("keydown", key, true);
      const off = () => close();
      $(".step.on")?.addEventListener("scroll", off, { once: true });
      cur = { close() { menu.remove(); btn.setAttribute("aria-expanded", "false"); document.removeEventListener("keydown", key, true); } };
    }
    btn.onclick = () => (btn.getAttribute("aria-expanded") === "true" ? close() : open());
    btn.onkeydown = (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); open(); } };
    sel._dd = sync;
    sync();
  }
  return { enhance, close };
})();

let saveChain = Promise.resolve();
function save(patch) {
  saveChain = saveChain
    .catch(() => {})
    .then(async () => {
      cfg = { ...(await invoke("get_settings")), ...patch };
      await invoke("set_settings", { s: cfg });
    });
  return saveChain;
}

function go(n) {
  if (n < 0 || n > LAST) return;
  dd.close();
  steps.forEach((el, i) => {
    el.classList.toggle("out", i < n);
    el.classList.toggle("on", i === n);
  });
  state.step = n;
  document.querySelectorAll("#stepper [data-jump]").forEach((b) => {
    const i = Number(b.dataset.jump);
    if (i === n) b.setAttribute("aria-current", "step");
    else b.removeAttribute("aria-current");
    b.classList.toggle("done", i < n);
    const num = b.querySelector(".snum");
    if (num) num.textContent = i < n ? "✓" : String(i + 1);
  });
  $("#nav").classList.toggle("hide", n === 0 || n === LAST);
  $("#back").style.visibility = n <= 1 ? "hidden" : "visible";
  if (n === 1) loadClients();
  if (n === 2) loadTiers();
  if (n === 3) loadProjects();
  if (n === 4) loadPerms();
  if (n === 5) loadVoice();
  if (n === LAST) summary();
  gate();
}
window.__go = go;

function gate() { const n = $("#next"); if (n) n.disabled = state.step === 1 && !state.client; }

function icon(id, name) {
  const d = document.createElement("div");
  d.className = "ico";
  if (icons[id]) {
    const im = new Image();
    im.alt = "";
    im.src = `icons/${icons[id]}.svg`;
    d.appendChild(im);
  } else d.innerHTML = `<b>${name[0].toUpperCase()}</b>`;
  return d;
}

function tick() {
  const t = document.createElement("div");
  t.className = "tick";
  t.innerHTML = `<svg viewBox="0 0 12 12"><path d="M2 6.5l2.6 2.6L10 3.5"/></svg>`;
  return t;
}

function chip(text, free) {
  const c = document.createElement("span");
  c.className = "chip" + (free ? " free" : "");
  c.textContent = text;
  return c;
}

/* ---- 1. AI provider ---- */
function clientBadge(c) {
  if (c.free_local) return [T("ai.badge.local"), true];
  if (c.id === "antigravity" || c.id === "gemini" || c.id === "qwen") return [T("ai.badge.free"), true];
  return null;
}

function renderClientFooter(c) {
  const assist = $("#clientAssist");
  const links = $("#clientLinks");
  if (!assist || !links) return;
  if (!c) { assist.hidden = true; links.hidden = true; return; }

  // Installed client: keep UI spotless — NO big install/sign-in banner, only quiet footer links.
  if (c.found) {
    assist.hidden = true;
    links.hidden = false;
    links.innerHTML = "";
    const signin = document.createElement("button");
    signin.type = "button";
    signin.className = "text-link";
    signin.textContent = T("ai.signinBtn");
    signin.onclick = async () => {
      try { $("#clientNote").textContent = await invoke("login_client", { clientId: c.id }); }
      catch (e) { $("#clientNote").textContent = String(e); }
    };
    links.append(signin);
    if (c.docs_url) {
      const doc = document.createElement("button");
      doc.type = "button";
      doc.className = "text-link";
      doc.textContent = T("ai.docsBtn");
      doc.onclick = () => invoke("open_url", { url: c.docs_url }).catch((e) => { $("#clientNote").textContent = String(e); });
      links.append(doc);
    }
    return;
  }

  // Not-installed client: show crisp inline install panel.
  links.hidden = true;
  assist.hidden = false;
  assist.innerHTML = "";
  const head = document.createElement("div");
  head.className = "assist-head";
  head.innerHTML = "<b></b><span></span>";
  $("b", head).textContent = c.name;
  $("span", head).textContent = T(`ai.desc.${c.id}`);
  const acts = document.createElement("div");
  acts.className = "assist-actions";

  if (c.auto_install) {
    const inst = document.createElement("button");
    inst.type = "button";
    inst.className = "primary";
    inst.textContent = T("ai.installBtn");
    let approved = null;
    inst.onclick = async () => {
      inst.disabled = true;
      try {
        if (!approved) {
          // Betikle kurulan istemci: önce indir ve özetini göster; kullanıcı onaylamadan çalıştırma.
          const pre = await invoke("install_prepare", { clientId: c.id });
          if (pre) {
            approved = pre.sha256;
            $("#clientNote").textContent = T("ai.verifyNote", { url: pre.url, sha: pre.sha256, bytes: pre.bytes });
            inst.textContent = T("ai.approveBtn");
            inst.disabled = false;
            return;
          }
        }
        inst.textContent = T("ai.installing");
        $("#clientNote").textContent = T("ai.installNote", { name: c.name });
        const msg = await invoke("install_client", { clientId: c.id, approvedSha: approved });
        $("#clientNote").textContent = msg;
        await loadClients(c.id);
      } catch (e) {
        approved = null;
        $("#clientNote").textContent = String(e);
        inst.disabled = false;
        inst.textContent = T("ai.retry");
      }
    };
    acts.append(inst);
  }
  if (c.docs_url) {
    const doc = document.createElement("button");
    doc.type = "button";
    doc.className = "ghost";
    doc.textContent = T("ai.docsBtn");
    doc.onclick = () => invoke("open_url", { url: c.docs_url }).catch((e) => { $("#clientNote").textContent = String(e); });
    acts.append(doc);
  }
  const rescan = document.createElement("button");
  rescan.type = "button";
  rescan.className = "ghost";
  rescan.textContent = T("ai.rescanBtn");
  rescan.onclick = () => loadClients(c.id);
  acts.append(rescan);

  assist.append(head, acts);
}

listen("client-install-status", (e) => {
  if (e?.payload?.msg && $("#clientNote")) $("#clientNote").textContent = e.payload.msg;
});

async function loadClients(focusId) {
  cfg = await invoke("get_settings");
  const list = await invoke("detect_clients");
  const box = $("#clients");
  if (!box) return;
  box.innerHTML = "";
  const order = [...list].sort((a, b) => b.found - a.found);
  let activeObj = null;

  const selectFound = async (c, el) => {
    box.querySelectorAll(".card").forEach((x) => { x.classList.remove("sel"); x.classList.remove("pick"); });
    el.classList.add("sel");
    const changed = state.client !== c.id;
    state.client = c.id; state.clientName = c.name;
    renderClientFooter(c);
    const defaultTiers = c.id === "claude"
      ? { light: "haiku", medium: "sonnet", heavy: "opus" }
      : { light: null, medium: null, heavy: null };
    await save(changed ? { client: c.id, tiers: defaultTiers } : { client: c.id });
    gate();
    if (changed) { delete modelCache[c.id]; dirty(); }
  };

  order.forEach((c, i) => {
    const el = document.createElement("button");
    el.type = "button";
    const isSel = cfg.client === c.id && c.found;
    el.className = "card" + (c.found ? "" : " na") + (isSel ? " sel" : "");
    el.style.setProperty("--i", i);
    const info = document.createElement("div");
    info.className = "info";
    info.innerHTML = "<b></b><span></span>";
    $("b", info).textContent = c.name;
    $("span", info).textContent = c.found ? T("ai.ready") : T("ai.installable");
    el.append(icon(c.id, c.name), info);
    const badge = clientBadge(c);
    if (badge) el.append(chip(badge[0], badge[1]));
    if (c.found) el.append(tick());

    if (isSel) { state.client = c.id; state.clientName = c.name; activeObj = c; }
    if (focusId && c.id === focusId) {
      activeObj = c;
      if (c.found && !isSel) {
        el.classList.add("sel");
        state.client = c.id; state.clientName = c.name;
        const defaultTiers = c.id === "claude"
          ? { light: "haiku", medium: "sonnet", heavy: "opus" }
          : { light: null, medium: null, heavy: null };
        save({ client: c.id, tiers: defaultTiers }).catch(() => {});
      } else if (!c.found) {
        el.classList.add("pick");
      }
    }

    el.onclick = async () => {
      if (c.found) {
        await selectFound(c, el);
      } else {
        box.querySelectorAll(".card").forEach((x) => x.classList.remove("pick"));
        el.classList.add("pick");
        renderClientFooter(c);
      }
    };
    box.appendChild(el);
  });

  if (!activeObj) {
    activeObj = order.find((c) => c.found) || order.find((c) => c.id === "antigravity") || order[0];
  }
  renderClientFooter(activeObj);
  if (!list.some((c) => c.found)) {
    $("#clientNote").textContent = T("ai.noneFound");
  } else if (!focusId) {
    $("#clientNote").textContent = "";
  }
  gate();
  loadMcpBridge().catch(() => {});
}

async function loadMcpBridge() {
  const ul = $("#mcpBridgeList");
  if (!ul) return;
  const note = $("#mcpBridgeNote");
  const allBtn = $("#mcpConnectAll");
  if (allBtn && !allBtn.dataset.bound) {
    allBtn.dataset.bound = "1";
    allBtn.onclick = async () => {
      allBtn.disabled = true;
      try {
        const msg = await invoke("toggle_mcp_integration", { clientId: "all", connect: true });
        if (note) note.textContent = msg;
      } catch (e) { if (note) note.textContent = String(e); }
      allBtn.disabled = false;
      loadMcpBridge().catch(() => {});
    };
  }
  const items = await invoke("mcp_integrations");
  ul.innerHTML = "";
  const sorted = [...items].sort((a, b) => (b.installed - a.installed) || (b.connected - a.connected));
  sorted.forEach((it) => {
    const li = document.createElement("li");
    const info = document.createElement("div");
    info.innerHTML = "<b></b><small style='display:block;opacity:.7'></small>";
    $("b", info).textContent = it.name;
    $("small", info).textContent = it.connected
      ? T("ai.bridgeConnected")
      : (it.installed ? T("ai.ready") : T("ai.bridgeNotInstalled"));
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = it.connected ? "link" : "ghost";
    btn.textContent = it.connected ? T("ai.bridgeDisconnect") : T("ai.bridgeConnect");
    btn.disabled = !it.installed && !it.connected;
    btn.onclick = async () => {
      btn.disabled = true;
      try {
        const msg = await invoke("toggle_mcp_integration", { clientId: it.id, connect: !it.connected });
        if (note) note.textContent = msg;
      } catch (e) { if (note) note.textContent = String(e); }
      loadMcpBridge().catch(() => {});
    };
    li.append(info, btn);
    ul.appendChild(li);
  });
}

/* ---- 2. Models ---- */
function modelIcon(o) {
  const t = `${o.id} ${o.name} ${o.model}`.toLowerCase();
  if (/claude|haiku|sonnet|opus|fable/.test(t)) return "claude-color";
  if (/gemini/.test(t)) return "geminicli-color";
  if (/qwen/.test(t)) return "qwen-color";
  return icons[state.client] || "";
}
let modelCache = {};
async function loadTiers() {
  const box = $("#tiers");
  if (!box) return;
  box.innerHTML = '<div class="skel"></div><div class="skel"></div><div class="skel"></div>';
  let m = modelCache[state.client];
  if (!m) {
    try { m = modelCache[state.client] = await invoke("client_models", { clientId: state.client }); }
    catch (e) { box.innerHTML = ""; box.textContent = T("models.readErr", { err: e }); return; }
  }
  cfg = await invoke("get_settings");
  const defaults = state.client === "claude" ? { light: "haiku", medium: "sonnet", heavy: "opus" } : {};
  const t = cfg.tiers || {};
  if (state.client === "claude" && !t.light && !t.medium && !t.heavy) {
    save({ tiers: defaults }).catch(() => {});
  }
  const tierInfo = [
    ["light", T("models.light"), T("models.lightSub")],
    ["medium", T("models.medium"), T("models.mediumSub")],
    ["heavy", T("models.heavy"), T("models.heavySub")],
  ];
  box.innerHTML = "";
  tierInfo.forEach(([key, label, hint], i) => {
    const row = document.createElement("div");
    row.className = "tier";
    row.style.setProperty("--i", i);
    row.innerHTML = `<div class="info"><b></b><span></span></div>`;
    $("b", row).textContent = label;
    $("span", row).textContent = hint;
    const sel = document.createElement("select");
    sel.setAttribute("aria-label", label);
    sel.add(new Option(T("models.default"), ""));
    m.models.forEach((o) => {
      const opt = new Option(o.note ? `${o.name} · ${o.note}` : o.name, o.id);
      opt.dataset.icon = modelIcon(o);
      if (o.model && o.model !== o.name) opt.dataset.badge = o.model;
      sel.add(opt);
    });
    sel.value = t[key] ?? defaults[key] ?? "";
    if (sel.value !== (t[key] ?? defaults[key] ?? "")) sel.value = "";
    sel.onchange = () => saveTiers();
    row.appendChild(sel);
    dd.enhance(sel);
    row.dataset.key = key;
    box.appendChild(row);
  });
  const routing = cfg.routing || "auto";
  setRouting(routing, false);
  $("#cn").textContent = cfg.max_consults ?? 8;
  $("#manualTier").value = cfg.code_tier || "medium";
  dd.enhance($("#manualTier"));
}
async function saveTiers() {
  const tiers = {};
  document.querySelectorAll("#tiers .tier").forEach((r) => { tiers[r.dataset.key] = $("select", r).value || null; });
  await save({ tiers });
  const mn = $("#modelsNote");
  if (mn) mn.textContent = T("models.saved");
}
function setRouting(v, persist = true) {
  document.querySelectorAll("#routing button").forEach((b) => b.setAttribute("aria-checked", b.dataset.v === v));
  $("#autoRow").hidden = v !== "auto";
  $("#manualRow").hidden = v !== "manual";
  if (persist) applyRouting();
}
async function applyRouting() {
  const v = $("#routing [aria-checked=true]")?.dataset.v || "auto";
  const tier = $("#manualTier").value;
  await save(v === "manual" ? { routing: v, code_tier: tier, control_tier: tier } : { routing: v, control_tier: "light", code_tier: "medium" });
  const mn = $("#modelsNote");
  if (mn) {
    const names = { light: T("models.light"), medium: T("models.medium"), heavy: T("models.heavy") };
    mn.textContent = v === "manual" ? T("models.manualOn", { tier: names[tier] || tier }) : T("models.autoOn");
  }
}
document.querySelectorAll("#routing button").forEach((b) => (b.onclick = () => setRouting(b.dataset.v)));
if ($("#manualTier")) $("#manualTier").onchange = applyRouting;
const bump = (d) => async () => {
  const n = Math.max(0, Math.min(10, +$("#cn").textContent + d));
  $("#cn").textContent = n;
  await save({ max_consults: n });
};
if ($("#cm")) $("#cm").onclick = bump(-1);
if ($("#cp")) $("#cp").onclick = bump(1);

/* ---- 3. Projects ---- */
async function loadProjects() {
  cfg = await invoke("get_settings");
  renderProjects();
  $("#cmds").setAttribute("aria-checked", !!cfg.allow_commands);
  $("#instr").value = cfg.instructions || "";
}
function renderProjects() {
  const ul = $("#projects");
  if (!ul) return;
  ul.innerHTML = "";
  (cfg.projects || []).forEach((p, i) => {
    const li = document.createElement("li");
    li.style.setProperty("--i", i);
    li.innerHTML = `<div class="info"><b></b><span></span></div>`;
    $("b", li).textContent = p.name;
    $("span", li).textContent = p.path;
    const rm = document.createElement("button");
    rm.type = "button";
    rm.className = "btn";
    rm.textContent = T("proj.remove");
    rm.onclick = async () => { await save({ projects: cfg.projects.filter((x) => x.path !== p.path) }); renderProjects(); };
    li.appendChild(rm);
    ul.appendChild(li);
  });
}
on("#addProject", async () => {
  const p = await invoke("add_project");
  if (p) { cfg = await invoke("get_settings"); renderProjects(); }
});
on("#cmds", async () => {
  const onVal = $("#cmds").getAttribute("aria-checked") !== "true";
  $("#cmds").setAttribute("aria-checked", onVal);
  await save({ allow_commands: onVal });
});
if ($("#instr")) $("#instr").onchange = () => { save({ instructions: $("#instr").value }); dirty(); };

/* ---- 4. Permissions ---- */
async function loadPerms() {
  const ul = $("#perms");
  if (!ul) return;
  const list = await invoke("check_permissions");
  ul.innerHTML = "";
  list.forEach((p, i) => {
    const li = document.createElement("li");
    li.className = p.state === "ok" ? "ok" : p.state === "todo" ? "todo" : "info-s";
    li.style.setProperty("--i", i);
    li.innerHTML = `<span class="led"></span><div class="info"><b></b><span></span><div class="hintline" hidden></div></div>`;
    $("b", li).textContent = p.title;
    $(".info span", li).textContent = p.why;
    if (p.hint && p.state !== "ok") { const h = $(".hintline", li); h.hidden = false; h.textContent = p.hint; }
    if (p.fixable) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "btn";
      b.textContent = T("perms.grant");
      b.onclick = async () => {
        b.disabled = true;
        try { await invoke("fix_permission", { id: p.id }); } catch { b.textContent = T("perms.failed"); return; }
        loadPerms();
      };
      li.appendChild(b);
    } else if (p.state === "ok") li.appendChild(chip(T("perms.ready"), true));
    ul.appendChild(li);
  });
}

/* ---- 5. Voice ---- */
const bars = {};
async function loadVoice() {
  cfg = await invoke("get_settings");
  const lang = $("#lang");
  if (lang.options.length < 2) {
    for (const [code, native, english] of await invoke("languages")) {
      const o = new Option(native === english ? native : `${native} · ${english}`, code);
      o.dataset.search = `${native} ${english} ${code}`.toLocaleLowerCase();
      lang.append(o);
    }
  } else {
    lang.options[0].text = T("voice.langAuto");
  }
  lang.value = cfg.lang || "";
  lang.onchange = () => save({ lang: lang.value });
  dd.enhance(lang);

  const mic = $("#mic");
  mic.innerHTML = "";
  mic.add(new Option(T("voice.micSys"), ""));
  (await invoke("list_mics")).forEach((n) => mic.add(new Option(n, n)));
  mic.value = cfg.mic || "";
  mic.onchange = () => save({ mic: mic.value || null });
  dd.enhance(mic);

  const aecRow = $("#aecRow"), aecSw = $("#echoCancel");
  if (aecRow && aecSw) {
    const avail = await invoke("aec_available").catch(() => false);
    aecRow.hidden = !avail;
    if (avail) {
      aecSw.setAttribute("aria-checked", String(!!cfg.echo_cancel));
      aecSw.onclick = async () => {
        const next = aecSw.getAttribute("aria-checked") !== "true";
        aecSw.disabled = true;
        try {
          const applied = await invoke("set_echo_cancel", { enabled: next });
          aecSw.setAttribute("aria-checked", String(!!applied));
          if (cfg) cfg.echo_cancel = !!applied;
          const note = $("#modelNote");
          if (note) note.textContent = T(applied ? "voice.aecOn" : "voice.aecOff");
        } catch (e) {
          const note = $("#modelNote");
          if (note) note.textContent = String(e);
        } finally {
          aecSw.disabled = false;
        }
      };
    }
  }

  const wp = $("#wakePhrase"), wr = $("#wakeReset");
  const syncWakeText = (phrase) => {
    const w = phrase && phrase.replace(/[^\p{L}\p{N}]/gu, "").length >= 2 ? phrase.trim() : "Hey Vyra";
    const asub = $("#alwaysSub"), fsub = $("#followupSub"), fu = $("#followup");
    if (asub) asub.textContent = T("voice.alwaysSub", { wake: w });
    if (fsub) fsub.textContent = T("voice.followupSub", { wake: w });
    if (fu) {
      const labels = {
        "0": T("voice.fu0", { wake: w }),
        "6": T("voice.fu6"),
        "10": T("voice.fu10"),
        "15": T("voice.fu15"),
        "25": T("voice.fu25"),
      };
      [...fu.options].forEach((o) => { if (labels[o.value]) o.text = labels[o.value]; });
      dd.enhance(fu);
    }
    if (wr) wr.hidden = w.toLowerCase() === "hey vyra";
    return w;
  };
  if (wp) {
    const curWake = syncWakeText(cfg.wake_phrase || "Hey Vyra");
    wp.value = curWake;
    let wakeT;
    const commitWake = async (normalize) => {
      clearTimeout(wakeT);
      const eff = syncWakeText(wp.value.trim());
      if (normalize) wp.value = eff;
      await save({ wake_phrase: eff });
      const note = $("#modelNote");
      if (note) note.textContent = T("voice.wakeSaved", { wake: eff });
    };
    wp.oninput = () => { syncWakeText(wp.value); clearTimeout(wakeT); wakeT = setTimeout(() => commitWake(false), 350); };
    wp.onchange = () => commitWake(true);
    wp.onblur = () => commitWake(true);
    wp.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); commitWake(true); wp.blur(); } };
    if (wr) wr.onclick = () => { wp.value = "Hey Vyra"; commitWake(true); };
  }
  const fu = $("#followup");
  if (fu) {
    const val = String(cfg.followup_secs ?? 15);
    fu.value = [...fu.options].some((o) => o.value === val) ? val : "15";
    fu.onchange = () => save({ followup_secs: Number(fu.value) });
    dd.enhance(fu);
  }

  const box = $("#models");
  box.innerHTML = "";
  const list = await invoke("list_models");
  list.forEach((m, i) => {
    const el = document.createElement("button");
    el.type = "button";
    el.className = "card" + (cfg.model === m.id ? " sel" : "");
    el.style.setProperty("--i", i);
    const [title, note] = m.label.split(" (");
    const info = document.createElement("div");
    info.className = "info";
    info.innerHTML = "<b></b><span></span>";
    $("b", info).textContent = title;
    $("span", info).textContent = `${m.size_mb} MB · ${m.license}` + (note ? " · " + note.replace(/\)$/, "") : "");
    const bar = document.createElement("div");
    bar.className = "bar";
    bar.hidden = true;
    bar.innerHTML = "<i></i>";
    info.appendChild(bar);
    bars[m.id] = bar;
    el.append(info);
    if (m.installed) el.append(chip(T("voice.installed"), true));
    else if (m.id === "large-v3-turbo-q5_0") el.append(chip(T("voice.recGpu"), true));
    else if (m.id === "small-q5_1") el.append(chip(T("voice.recCpu"), true));
    el.append(tick());
    if (cfg.model === m.id) state.model = m.id;
    el.onclick = async () => {
      if (el.dataset.busy) return;
      if (!m.installed) {
        el.dataset.busy = 1;
        bar.hidden = false;
        bar.classList.add("indef");
        $("#modelNote").textContent = T("voice.downloading");
        try { await invoke("download_model", { id: m.id }); }
        catch (e) { $("#modelNote").textContent = T("voice.downloadErr", { err: e }); bar.hidden = true; delete el.dataset.busy; return; }
        delete el.dataset.busy;
        bar.hidden = true;
        m.installed = true;
        el.querySelector(".chip")?.remove();
        el.insertBefore(chip(T("voice.installed"), true), $(".tick", el));
        $("#modelNote").textContent = T("voice.verified");
      }
      box.querySelectorAll(".card").forEach((x) => x.classList.remove("sel"));
      el.classList.add("sel");
      state.model = m.id;
      save({ model: m.id });
    };
    box.appendChild(el);
  });
  $("#modelNote").textContent = cfg.model ? "" : T("voice.optional");
  if (list.some((m) => m.installed)) {
    invoke("ensure_vad").then((did) => {
      if (did) $("#modelNote").textContent = T("voice.vadOk");
    }).catch(() => {});
  }
}
listen("model-progress", (e) => {
  const b = bars[e.payload.id];
  if (!b) return;
  b.classList.remove("indef");
  $("i", b).style.width = e.payload.percent + "%";
});

/* ---- Display & Appearance ---- */
async function loadMonitors() {
  const map = $("#monMap"), sel = $("#pillMonitor"), vis = $("#visionScope");
  if (!map || !sel || !vis) return;
  cfg = await invoke("get_settings");
  const list = await invoke("list_monitors");
  let cur = cfg.monitor || "auto";
  if (cur === "all") cur = "auto";
  const xs = list.map((m) => m.x);
  const minX = list.length ? Math.min(...xs) : 0;
  const maxX = list.length ? Math.max(...xs) : 0;

  sel.innerHTML = "";
  sel.add(new Option(T("screen.monAuto"), "auto"));
  sel.add(new Option(T("screen.monPrimary"), "primary"));
  list.forEach((m) => {
    const orient = m.height > m.width ? T("screen.monPortrait") : T("screen.monLandscape");
    const side = list.length > 1 ? (m.x === minX ? ` · ${T("screen.monLeft")}` : m.x === maxX ? ` · ${T("screen.monRight")}` : "") : "";
    const tag = m.primary ? ` · ${T("screen.monMain")}` : "";
    const o = new Option(`${m.name} · ${m.width}×${m.height} · ${orient}${side}${tag}`, m.name);
    o.dataset.search = `${m.name} ${m.width}x${m.height} ${orient} ${side} ${tag}`.toLocaleLowerCase();
    sel.add(o);
  });
  sel.value = [...sel.options].some((o) => o.value.toLowerCase() === cur.toLowerCase())
    ? [...sel.options].find((o) => o.value.toLowerCase() === cur.toLowerCase()).value
    : "auto";
  dd.enhance(sel);

  vis.options[0].text = T("screen.visAll");
  vis.options[1].text = T("screen.visActive");
  vis.options[2].text = T("screen.visPill");
  vis.value = ["all", "active", "pill"].includes(cfg.vision_scope) ? cfg.vision_scope : "all";
  dd.enhance(vis);

  const paintMap = (mode) => {
    map.innerHTML = "";
    if (!list.length) return;
    const x0 = Math.min(...list.map((m) => m.x));
    const y0 = Math.min(...list.map((m) => m.y));
    const x1 = Math.max(...list.map((m) => m.x + m.width));
    const y1 = Math.max(...list.map((m) => m.y + m.height));
    const pad = 18;
    const cw = (map.clientWidth || 600) - pad * 2;
    const ch = (map.clientHeight || 176) - pad * 2;
    const scale = Math.min(cw / Math.max(1, x1 - x0), ch / Math.max(1, y1 - y0));
    const ox = pad + (cw - (x1 - x0) * scale) / 2;
    const oy = pad + (ch - (y1 - y0) * scale) / 2;

    list.forEach((m) => {
      const btn = document.createElement("button");
      btn.type = "button";
      const isAuto = mode === "auto";
      const isSel = !isAuto && ((mode === "primary" && m.primary) || mode.toLowerCase() === m.name.toLowerCase());
      btn.className = "mon-box" + (isSel ? " sel" : isAuto ? " auto" : "");
      const gap = 3;
      btn.style.left = Math.round(ox + (m.x - x0) * scale + gap) + "px";
      btn.style.top = Math.round(oy + (m.y - y0) * scale + gap) + "px";
      btn.style.width = Math.max(44, Math.round(m.width * scale - gap * 2)) + "px";
      btn.style.height = Math.max(36, Math.round(m.height * scale - gap * 2)) + "px";
      btn.innerHTML = '<i class="mon-pill" aria-hidden="true"></i><b></b><span></span>';
      $("b", btn).textContent = m.name;
      $("span", btn).textContent = `${m.width}×${m.height}`;
      btn.onclick = () => applyMonitor(m.name);
      map.append(btn);
    });
  };

  const applyMonitor = async (val) => {
    sel.value = val;
    dd.enhance(sel);
    paintMap(val);
    try {
      await invoke("set_monitor", { monitor: val === "auto" ? null : val });
      $("#monitorNote").textContent = val === "auto"
        ? T("screen.monPinnedAuto")
        : val === "primary"
          ? T("screen.monPinnedPrimary")
          : T("screen.monPinnedOne", { name: val });
    } catch (e) {
      $("#monitorNote").textContent = String(e);
    }
  };

  sel.onchange = () => applyMonitor(sel.value);
  vis.onchange = async () => {
    try {
      await invoke("set_vision_scope", { scope: vis.value });
      $("#monitorNote").textContent = vis.value === "all"
        ? T("screen.visNoteAll")
        : vis.value === "active"
          ? T("screen.visNoteActive")
          : T("screen.visNotePill");
    } catch (e) {
      $("#monitorNote").textContent = String(e);
    }
  };

  paintMap(sel.value);
  const speedBox = $("#actionSpeed");
  if (speedBox) {
    const curSpd = ["deliberate", "balanced", "fast"].includes(cfg.action_speed) ? cfg.action_speed : "fast";
    const spdLabels = {
      deliberate: T("screen.spdDelib"),
      balanced: T("screen.spdBal"),
      fast: T("screen.spdFast"),
    };
    const setSpd = async (v, persist) => {
      speedBox.querySelectorAll("button").forEach((b) => b.setAttribute("aria-checked", b.dataset.v === v));
      if (persist) {
        await save({ action_speed: v });
        $("#monitorNote").textContent = T("screen.spdSaved", { label: spdLabels[v] || v });
      }
    };
    setSpd(curSpd, false);
    speedBox.querySelectorAll("button").forEach((b) => (b.onclick = () => setSpd(b.dataset.v, true)));
  }

  const fxSw = $("#cursorFx");
  if (fxSw) {
    fxSw.setAttribute("aria-checked", String(cfg.cursor_fx !== false));
    fxSw.onclick = async () => {
      const next = fxSw.getAttribute("aria-checked") !== "true";
      fxSw.setAttribute("aria-checked", String(next));
      try {
        await invoke("set_cursor_fx", { enabled: next });
        cfg.cursor_fx = next;
        $("#monitorNote").textContent = next ? T("screen.fxOn") : T("screen.fxOff");
      } catch (e) { $("#monitorNote").textContent = String(e); }
    };
  }

  const asSw = $("#autostartSw");
  if (asSw) {
    let curAs = cfg.autostart !== false;
    try { curAs = await invoke("get_autostart"); } catch {}
    asSw.setAttribute("aria-checked", String(curAs));
    asSw.onclick = async () => {
      const next = asSw.getAttribute("aria-checked") !== "true";
      asSw.setAttribute("aria-checked", String(next));
      try {
        await invoke("set_autostart", { enabled: next });
        cfg.autostart = next;
        $("#monitorNote").textContent = next ? T("screen.autoOn") : T("screen.autoOff");
      } catch (e) {
        asSw.setAttribute("aria-checked", String(!next));
        $("#monitorNote").textContent = String(e);
      }
    };
  }
  bindAppearanceControls();
  $("#monitorNote").textContent = T("screen.monDetected", { n: list.length });
}

/* ---- Memory & Profile ---- */
async function loadMemory() {
  const pre = $("#machineInfo");
  if (!pre) return;
  const render = (mem) => {
    const chips = $("#vocabChips");
    chips.innerHTML = "";
    (mem.vocab || []).forEach((w) => {
      const sp = document.createElement("span");
      sp.className = "vchip";
      sp.textContent = w;
      const x = document.createElement("button");
      x.type = "button";
      x.textContent = "×";
      x.onclick = async () => render(await invoke("memory_forget", { query: w }));
      sp.appendChild(x);
      chips.appendChild(sp);
    });
    const ul = $("#memList");
    ul.innerHTML = "";
    const rows = [
      ...(mem.facts || []).map((f) => ({ label: `[${f.kind}] ${f.key}`, val: f.value, q: f.key })),
      ...(mem.procedures || []).map((p) => ({ label: `[${p.app}] ${p.task}`, val: p.steps, q: p.task })),
    ];
    $("#memNote").textContent = rows.length ? T("mem.count", { n: rows.length }) : T("mem.empty");
    rows.forEach((r, i) => {
      const li = document.createElement("li");
      li.style.setProperty("--i", i);
      li.innerHTML = `<div class="info"><b></b><span></span></div>`;
      $("b", li).textContent = r.label;
      $("span", li).textContent = r.val;
      const rm = document.createElement("button");
      rm.type = "button";
      rm.className = "btn";
      rm.textContent = T("mem.delete");
      rm.onclick = async () => { render(await invoke("memory_forget", { query: r.q })); dirty(); };
      li.appendChild(rm);
      ul.appendChild(li);
    });
  };
  try {
    pre.textContent = await invoke("machine_summary");
    render(await invoke("memory_get"));
  } catch (e) {
    pre.textContent = String(e);
  }
  const ref = $("#memRefresh");
  if (ref && !ref.dataset.bound) {
    ref.dataset.bound = "1";
    ref.onclick = async () => { pre.textContent = await invoke("machine_summary"); };
  }
  const va = $("#vocabAdd"), vi = $("#vocabIn");
  if (va && !va.dataset.bound) {
    va.dataset.bound = "1";
    const addV = async () => {
      const v = vi.value.trim();
      if (!v) return;
      render(await invoke("memory_add_vocab", { terms: v }));
      vi.value = "";
    };
    va.onclick = addV;
    vi.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); addV(); } };
  }
  const ma = $("#memAdd"), mk = $("#memKey"), mv = $("#memVal");
  if (ma && !ma.dataset.bound) {
    ma.dataset.bound = "1";
    const addM = async () => {
      const k = mk.value.trim(), v = mv.value.trim();
      if (!k || !v) return;
      try {
        render(await invoke("memory_add", { kind: "alias", key: k, value: v }));
        mk.value = ""; mv.value = "";
        dirty();
      } catch (e) { $("#memNote").textContent = String(e); }
    };
    ma.onclick = addM;
    mv.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); addM(); } };
  }
  const mc = $("#memClear");
  if (mc && !mc.dataset.bound) {
    mc.dataset.bound = "1";
    mc.onclick = async () => { render(await invoke("memory_clear")); dirty(); };
  }
}

/* ---- 6. Finish ---- */
function summary() {
  const n = (cfg.projects || []).length;
  $("#summary").textContent = T("done.summary", {
    client: state.clientName || T("side.ai"),
    voice: state.model ? T("done.voiceOn") : T("done.voiceOff"),
    proj: n ? T("done.projN", { n }) : T("done.noProj"),
  });
  const wsub = $("#wizAlwaysSub");
  if (wsub) wsub.textContent = T("voice.alwaysSub", { wake: cfg.wake_phrase || "Hey Vyra" });
  const bindWizSw = (id, init, onToggle) => {
    const el = $(id);
    if (!el) return;
    el.setAttribute("aria-checked", String(init));
    el.onclick = () => {
      const next = el.getAttribute("aria-checked") !== "true";
      el.setAttribute("aria-checked", String(next));
      onToggle(next);
    };
  };
  bindWizSw("#wizAutostart", cfg.autostart !== false, (v) => { cfg.autostart = v; });
  bindWizSw("#wizCursorFx", cfg.cursor_fx !== false, (v) => { cfg.cursor_fx = v; });
  bindWizSw("#wizAlways", cfg.always_listen !== false, (v) => { cfg.always_listen = v; });
  const badge = $("#pcScanBadge"), txt = $("#pcScanText");
  if (badge && txt) {
    badge.hidden = false;
    invoke("machine_summary")
      .then((info) => {
        const first = String(info || "").split("\n").map((l) => l.trim()).filter(Boolean).slice(0, 2).join(" · ");
        txt.textContent = first ? T("done.scanned", { info: first }) : T("done.scannedFallback");
      })
      .catch(() => { badge.hidden = true; });
  }
}

on("#finish", async () => {
  const b = $("#finish");
  const lab = b.querySelector("span") || b;
  const note = $("#finishNote");
  b.disabled = true;
  note.classList.remove("err");
  lab.textContent = T("done.starting");
  note.textContent = T("done.startingNote");
  const withTimeout = (p, ms, msg) =>
    Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error(msg)), ms))]);
  try {
    const autoOn = $("#wizAutostart")?.getAttribute("aria-checked") !== "false";
    const fxOn = $("#wizCursorFx")?.getAttribute("aria-checked") !== "false";
    const alwaysOn = $("#wizAlways")?.getAttribute("aria-checked") !== "false";
    await save({
      autostart: autoOn,
      cursor_fx: fxOn,
      always_listen: alwaysOn,
      accent: window.VYRA_THEME?.current || cfg.accent || "mono",
      theme: window.VYRA_THEME?.mode || cfg.theme || "dark",
      ui_lang: window.VYRA_I18N?.lang || cfg.ui_lang || "en",
    });
    await invoke("set_autostart", { enabled: autoOn }).catch(() => {});
    await invoke("set_cursor_fx", { enabled: fxOn }).catch(() => {});
    await withTimeout(
      invoke("connect", { clientId: state.client || cfg.client || "claude" }),
      15000,
      T("done.timeout")
    );
    await withTimeout(invoke("finish_setup"), 5000, T("done.fail", { err: "setup" }));
    if (alwaysOn) invoke("voice_start").catch(() => {});
  } catch (e) {
    note.classList.add("err");
    note.textContent = T("done.fail", { err: e?.message || e });
    lab.textContent = T("ai.retry");
    b.disabled = false;
  }
});

if (!SETTINGS) (async () => {
  await loadClients();
  const dev = await invoke("dev_step");
  setTimeout(() => go(dev ?? 0), 50);
})();
