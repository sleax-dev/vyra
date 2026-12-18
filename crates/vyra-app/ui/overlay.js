(() => {
  const cv = document.getElementById("fx");
  const ctx = cv.getContext("2d");
  const badge = document.getElementById("badge");
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;

  let W = 0, H = 0, dpr = 1;
  function resize() {
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    W = window.innerWidth || 1;
    H = window.innerHeight || 1;
    cv.width = Math.round(W * dpr);
    cv.height = Math.round(H * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  resize();
  window.addEventListener("resize", resize);

  const TRAIL_TTL = 300;
  const RIPPLE_TTL = 320;
  const IDLE_FADE_MS = 720;

  let trail = [];
  let ripples = [];
  let cur = null;
  let badgePos = null;
  let lastActive = 0;
  let active = false;
  let raf = 0;
  let hideTimer = 0;

  function startStroke(x, y) {
    if (W !== window.innerWidth || H !== window.innerHeight) resize();
    const now = performance.now();
    trail = [{ x, y, t: now, drag: false }];
    cur = { x, y };
    if (!badgePos) badgePos = { x, y };
    lastActive = now;
    active = true;
    clearTimeout(hideTimer);
    badge.classList.add("on");
    ensureLoop();
  }

  function addPoint(x, y, drag) {
    if (W !== window.innerWidth || H !== window.innerHeight) resize();
    const now = performance.now();
    if (trail.length) {
      const prev = trail[trail.length - 1];
      if (now - prev.t > 110 || Math.hypot(x - prev.x, y - prev.y) > 260) {
        trail = [];
      }
    }
    cur = { x, y };
    if (!badgePos) badgePos = { x, y };
    const prev = trail[trail.length - 1];
    if (!prev || Math.hypot(x - prev.x, y - prev.y) >= 1.5) {
      trail.push({ x, y, t: now, drag: !!drag });
      if (trail.length > 48) trail.shift();
    }
    lastActive = now;
    active = true;
    clearTimeout(hideTimer);
    badge.classList.add("on");
    ensureLoop();
  }

  function addClick(x, y, btn) {
    if (W !== window.innerWidth || H !== window.innerHeight) resize();
    const now = performance.now();
    cur = { x, y };
    if (!badgePos) badgePos = { x, y };
    ripples.push({ x, y, t: now, btn: btn || "left" });
    if (btn === "double") {
      ripples.push({ x, y, t: now + 75, btn: "left" });
    }
    lastActive = now;
    active = true;
    clearTimeout(hideTimer);
    badge.classList.add("on");
    ensureLoop();
  }

  function clearSoon(ms) {
    active = false;
    badge.classList.remove("on");
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!active && !trail.length && !ripples.length) {
        cur = null;
        badgePos = null;
        badge.style.transform = "translate3d(-999px, -999px, 0) scale(0.92)";
        if (invoke) invoke("overlay_hide").catch(() => {});
      }
    }, ms);
  }

  function ensureLoop() {
    if (!raf) raf = requestAnimationFrame(frame);
  }

  function drawTaperedRibbon(now, tr) {
    const n = trail.length;
    if (n < 2) return;
    const head = trail[n - 1];
    const tail = trail[0];
    const headAge = Math.max(0, Math.min(1, 1 - (now - head.t) / TRAIL_TTL));
    if (headAge <= 0.02) return;

    const maxHalf = head.drag ? 4.2 : 2.7;
    const left = [];
    const right = [];
    for (let i = 0; i < n; i++) {
      const p = trail[i];
      const dx = i === 0 ? trail[1].x - p.x : i === n - 1 ? p.x - trail[i - 1].x : trail[i + 1].x - trail[i - 1].x;
      const dy = i === 0 ? trail[1].y - p.y : i === n - 1 ? p.y - trail[i - 1].y : trail[i + 1].y - trail[i - 1].y;
      const len = Math.hypot(dx, dy);
      const nx = len > 0.001 ? -dy / len : 0;
      const ny = len > 0.001 ? dx / len : 0;
      const frac = i / (n - 1);
      const age = Math.max(0, Math.min(1, 1 - (now - p.t) / TRAIL_TTL));
      const hw = maxHalf * Math.pow(frac, 1.35) * age;
      left.push([p.x + nx * hw, p.y + ny * hw]);
      right.push([p.x - nx * hw, p.y - ny * hw]);
    }

    const grad = ctx.createLinearGradient(tail.x, tail.y, head.x, head.y);
    grad.addColorStop(0, `rgba(${tr[0][0]},${tr[0][1]},${tr[0][2]},0)`);
    grad.addColorStop(0.45, `rgba(${tr[1][0]},${tr[1][1]},${tr[1][2]},${(0.42 * headAge).toFixed(3)})`);
    grad.addColorStop(1, `rgba(${tr[2][0]},${tr[2][1]},${tr[2][2]},${(0.88 * headAge).toFixed(3)})`);

    ctx.beginPath();
    ctx.moveTo(left[0][0], left[0][1]);
    for (let i = 1; i < n; i++) ctx.lineTo(left[i][0], left[i][1]);
    for (let i = n - 1; i >= 0; i--) ctx.lineTo(right[i][0], right[i][1]);
    ctx.closePath();
    ctx.fillStyle = grad;
    ctx.fill();

    ctx.fillStyle = `rgba(${tr[2][0]},${tr[2][1]},${tr[2][2]},${(0.9 * headAge).toFixed(3)})`;
    ctx.beginPath();
    ctx.arc(head.x, head.y, maxHalf * headAge, 0, Math.PI * 2);
    ctx.fill();
  }

  function frame(now) {
    raf = 0;
    ctx.clearRect(0, 0, W, H);
    const tr = window.VYRA_THEME?.palette?.trail || [[161, 161, 170], [228, 228, 231], [255, 255, 255]];

    // 1. Boncuksuz tek parça sivrilen kuyruk şeridi
    trail = trail.filter((p) => now - p.t < TRAIL_TTL);
    drawTaperedRibbon(now, tr);

    // 2. Keskin tek halka tıklama vuruşu
    ripples = ripples.filter((rp) => now - rp.t < RIPPLE_TTL);
    for (const rp of ripples) {
      const dt = now - rp.t;
      if (dt < 0) continue;
      const p = Math.min(1, dt / RIPPLE_TTL);
      const ease = 1 - Math.pow(1 - p, 3);
      const alpha = (1 - p) * (1 - p);
      const col = (rp.btn === "right" ? tr[0] : tr[2]).join(",");
      const radius = 3.5 + ease * 20.5;

      if (p < 0.35) {
        ctx.fillStyle = `rgba(${col},${((1 - p / 0.35) * 0.16).toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(rp.x, rp.y, radius * 0.72, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.strokeStyle = `rgba(${col},${(alpha * 0.92).toFixed(3)})`;
      ctx.lineWidth = Math.max(0.8, 1.85 * (1 - p * 0.55));
      ctx.beginPath();
      ctx.arc(rp.x, rp.y, radius, 0, Math.PI * 2);
      ctx.stroke();
    }

    // 3. İmleci sıkı takip eden "Vyra" rozeti
    if (cur && badgePos) {
      badgePos.x += (cur.x - badgePos.x) * 0.74;
      badgePos.y += (cur.y - badgePos.y) * 0.74;
      const bw = 58, bh = 22;
      let bx = badgePos.x + 14;
      let by = badgePos.y + 16;
      if (bx + bw > W - 8) bx = badgePos.x - bw - 10;
      if (by + bh > H - 8) by = badgePos.y - bh - 10;
      bx = Math.max(6, Math.round(bx));
      by = Math.max(6, Math.round(by));
      badge.style.transform = `translate3d(${bx}px, ${by}px, 0) scale(1)`;
    }

    if (active && now - lastActive > IDLE_FADE_MS) {
      clearSoon(180);
    }
    if (active || trail.length || ripples.length) {
      raf = requestAnimationFrame(frame);
    } else if (badge.classList.contains("on")) {
      clearSoon(140);
    }
  }

  if (listen) {
    listen("cursor-fx", ({ payload }) => {
      if (!payload) return;
      if (payload.t === "start") startStroke(payload.x, payload.y);
      else if (payload.t === "move") addPoint(payload.x, payload.y, false);
      else if (payload.t === "drag") addPoint(payload.x, payload.y, true);
      else if (payload.t === "click") addClick(payload.x, payload.y, payload.btn);
      else if (payload.t === "done" || payload.t === "yielded") {
        if (payload.t === "yielded") trail = [];
        clearSoon(180);
        ensureLoop();
      }
    });
  }

  window.__vyraFxDemo = { startStroke, addPoint, addClick, clearSoon };
})();
