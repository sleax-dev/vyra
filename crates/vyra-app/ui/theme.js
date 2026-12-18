/* Vyra studio palettes — dark & light modes, WCAG AA+ contrast, zero neon glow. */
(() => {
  const DARK = {
    mono:   { name: "Graphite", accent: "#F4F4F6", accentHover: "#FFFFFF", fg: "#0A0A0C", tint: "#1C1C22", border: "#3F3F4A", trail: [[161, 161, 170], [228, 228, 231], [255, 255, 255]] },
    cobalt: { name: "Cobalt",   accent: "#2563EB", accentHover: "#3B82F6", fg: "#FFFFFF", tint: "#131C30", border: "#2E58B8", trail: [[59, 130, 246], [96, 165, 250], [191, 219, 254]] },
    violet: { name: "Violet",   accent: "#7C3AED", accentHover: "#8B5CF6", fg: "#FFFFFF", tint: "#1C152E", border: "#6D3CD4", trail: [[124, 58, 237], [167, 139, 250], [221, 214, 254]] },
    teal:   { name: "Teal",     accent: "#2DD4BF", accentHover: "#5EEAD4", fg: "#042F2E", tint: "#102424", border: "#1F8A7E", trail: [[20, 184, 166], [45, 212, 191], [153, 246, 228]] },
    rose:   { name: "Rose",     accent: "#E11D48", accentHover: "#F43F5E", fg: "#FFFFFF", tint: "#28131A", border: "#B82848", trail: [[225, 29, 72], [251, 113, 133], [254, 205, 211]] },
    amber:  { name: "Amber",    accent: "#F59E0B", accentHover: "#FBBF24", fg: "#140D02", tint: "#241C10", border: "#B37714", trail: [[217, 119, 6], [251, 191, 36], [254, 240, 138]] },
  };

  const LIGHT = {
    mono:   { name: "Graphite", accent: "#111116", accentHover: "#27272F", fg: "#FFFFFF", tint: "#EFEFF4", border: "#111116", trail: [[113, 113, 122], [63, 63, 70], [17, 17, 22]] },
    cobalt: { name: "Cobalt",   accent: "#1D4ED8", accentHover: "#1E40AF", fg: "#FFFFFF", tint: "#EFF6FF", border: "#3B82F6", trail: [[37, 99, 235], [29, 78, 216], [30, 64, 175]] },
    violet: { name: "Violet",   accent: "#6D28D9", accentHover: "#5B21B6", fg: "#FFFFFF", tint: "#F5F3FF", border: "#8B5CF6", trail: [[124, 58, 237], [109, 40, 217], [91, 33, 182]] },
    teal:   { name: "Teal",     accent: "#0F766E", accentHover: "#115E59", fg: "#FFFFFF", tint: "#F0FDFA", border: "#14B8A6", trail: [[15, 118, 110], [13, 148, 136], [17, 94, 89]] },
    rose:   { name: "Rose",     accent: "#BE123C", accentHover: "#9F1239", fg: "#FFFFFF", tint: "#FFF1F2", border: "#F43F5E", trail: [[225, 29, 72], [190, 18, 60], [159, 18, 57]] },
    amber:  { name: "Amber",    accent: "#B45309", accentHover: "#92400E", fg: "#FFFFFF", tint: "#FFFBEB", border: "#D97706", trail: [[217, 119, 6], [180, 83, 9], [146, 64, 14]] },
  };

  const ALIAS = { indigo: "cobalt", cyan: "teal", emerald: "teal" };
  let current = "mono";
  let mode = "dark";

  function apply(key, nextMode) {
    if (nextMode === "light" || nextMode === "dark") mode = nextMode;
    const table = mode === "light" ? LIGHT : DARK;
    const k = table[key] ? key : (table[ALIAS[key]] ? ALIAS[key] : current);
    current = table[k] ? k : "mono";
    const p = table[current];
    const root = document.documentElement;
    root.dataset.theme = mode;
    root.dataset.accent = current;
    const r = root.style;
    r.setProperty("--accent", p.accent);
    r.setProperty("--accent-hover", p.accentHover);
    r.setProperty("--accent-fg", p.fg);
    r.setProperty("--accent-tint", p.tint);
    r.setProperty("--accent-border", p.border);
    document.querySelectorAll(".swatch").forEach((b) => {
      b.setAttribute("aria-checked", String(b.dataset.accent === current));
      if (b.dataset.accent === "mono") {
        b.style.setProperty("--c", mode === "light" ? "#111116" : "#F4F4F6");
      }
    });
    document.querySelectorAll("[data-theme-btn]").forEach((b) => {
      b.setAttribute("aria-checked", String(b.dataset.themeBtn === mode));
    });
    window.VYRA_THEME.current = current;
    window.VYRA_THEME.mode = mode;
    window.VYRA_THEME.palette = p;
  }

  window.VYRA_THEME = {
    PALETTES: DARK,
    apply,
    setMode: (m) => apply(current, m),
    current,
    mode,
    palette: DARK.mono,
  };
  apply("mono", "dark");

  const tauri = window.__TAURI__;
  if (tauri?.core?.invoke) {
    tauri.core.invoke("get_settings")
      .then((s) => { if (s) apply(s.accent || "mono", s.theme === "light" ? "light" : "dark"); })
      .catch(() => {});
  }
  if (tauri?.event?.listen) {
    tauri.event.listen("accent-changed", (e) => { if (e?.payload) apply(e.payload, mode); });
    tauri.event.listen("theme-changed", (e) => { if (e?.payload) apply(current, e.payload); });
  }
})();
