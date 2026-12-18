(() => {
  let all = [];

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function render() {
    const loc = window.VYRA_I18N?.lang === "tr" ? "tr" : "en";
    const fmt = new Intl.DateTimeFormat(loc, { dateStyle: "medium", timeStyle: "short" });
    const q = $("#q").value.trim().toLocaleLowerCase(loc);
    const rows = q ? all.filter((e) => (e.q + "\n" + e.a).toLocaleLowerCase(loc).includes(q)) : all;
    const list = $("#list");
    list.replaceChildren(...rows.map((e, i) => {
      const li = el("li"); li.style.setProperty("--i", i);
      const meta = el("div", "meta");
      const tagText = T(`hist.tag.${e.via}`) !== `hist.tag.${e.via}` ? T(`hist.tag.${e.via}`) : e.via;
      meta.append(el("span", null, fmt.format(new Date(e.t * 1000))), el("span", "via " + e.via, tagText));
      const again = el("button", null, T("hist.again")); again.type = "button";
      again.onclick = () => invoke("history_ask", { text: e.q }).catch(() => {});
      meta.append(again);
      const qq = el("p", "qq clamp", e.q), aa = el("p", "aa clamp", e.a);
      for (const p of [qq, aa]) p.onclick = () => { if (!getSelection().toString()) p.classList.toggle("clamp"); };
      li.append(meta, qq, aa);
      return li;
    }));
    $("#empty").hidden = all.length > 0;
    $("#clear").hidden = all.length === 0;
  }

  async function load() { all = await invoke("history_list"); render(); }
  $("#q").oninput = render;

  $("#clear").onclick = async () => {
    const b = $("#clear");
    if (b.dataset.sure) { await invoke("history_clear"); delete b.dataset.sure; b.textContent = T("hist.clear"); return; }
    b.dataset.sure = "1"; b.textContent = T("hist.clearSure");
    setTimeout(() => { delete b.dataset.sure; b.textContent = T("hist.clear"); }, 3000);
  };

  listen("history-changed", load);
  document.addEventListener("vyra-lang", render);
  load();
})();
