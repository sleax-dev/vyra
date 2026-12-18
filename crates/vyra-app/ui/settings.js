/* Settings window navigation, live language refresh, and always-listen toggle. */
(() => {
  const loaders = { ai: loadClients, models: loadTiers, voice: loadVoice, screen: loadMonitors, projects: loadProjects, memory: loadMemory, perms: loadPerms, history: () => {} };
  const loaded = new Set();
  let curPane = "ai";

  function show(name) {
    if (!loaders[name]) name = "ai";
    curPane = name;
    dd.close();
    document.querySelectorAll("#side [data-pane]").forEach((b) => (b.dataset.pane === name ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current")));
    document.querySelectorAll(".pane").forEach((p) => (p.hidden = p.dataset.pane !== name));
    if (!loaded.has(name) || name === "models" || name === "perms" || name === "screen" || name === "memory") {
      loaded.add(name);
      Promise.resolve(loaders[name]()).catch(() => {});
    }
  }
  document.querySelectorAll("#side [data-pane]").forEach((b) => (b.onclick = () => show(b.dataset.pane)));
  listen("settings-pane", (e) => show(e.payload));

  document.addEventListener("vyra-lang", () => {
    if (loaders[curPane]) Promise.resolve(loaders[curPane]()).catch(() => {});
  });

  document.addEventListener("vyra-dirty", () => ($("#apply").hidden = false));
  $("#applyBtn").onclick = async () => {
    const b = $("#applyBtn");
    b.disabled = true; b.textContent = T("nav.connecting");
    try {
      const s = await invoke("get_settings");
      await invoke("connect", { clientId: s.client });
      $("#apply").hidden = true;
    } catch (e) { $("#apply span").textContent = T("nav.connectFail", { err: e }); }
    b.disabled = false; b.textContent = T("nav.applyBtn");
  };

  const always = $("#always");
  always.onclick = async () => {
    const v = always.getAttribute("aria-checked") !== "true";
    always.setAttribute("aria-checked", v);
    try { await invoke("set_always_listen", { on: v }); } catch (e) { always.setAttribute("aria-checked", !v); $("#modelNote").textContent = String(e); }
  };
  listen("always-listen", (e) => always.setAttribute("aria-checked", !!e.payload));
  listen("monitor-changed", () => { if (loaded.has("screen")) loadMonitors().catch(() => {}); });
  listen("vision-changed", () => { if (loaded.has("screen")) loadMonitors().catch(() => {}); });

  (async () => {
    const s = await invoke("get_settings");
    always.setAttribute("aria-checked", !!s.always_listen);
    state.client = s.client;
    try { $("#ver").textContent = await window.__TAURI__.app.getVersion(); } catch {}
    show(location.hash.slice(1) || "ai");
  })();
})();
