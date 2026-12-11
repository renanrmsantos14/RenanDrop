"use strict";
// Lista rápida da área de transferência. Conversa com o app principal por `popup_rpc`.
// O conteúdo copiado entra sempre por textContent: nunca vira HTML.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const rpc = (cmd, args = {}) => invoke("popup_rpc", { cmd, args });
const $ = (id) => document.getElementById(id);

let items = [];
let sel = 0;
let timer = null;
const thumbs = new Map();

function label(it) {
  if (it.kind === "image") return "Imagem" + (it.ocr ? ": " + it.ocr.slice(0, 80) : "");
  if (it.kind === "file") return it.name || "Arquivo";
  return (it.text || "").replace(/\s+/g, " ").trim().slice(0, 160) || "(vazio)";
}
function sub(it) {
  const d = new Date(it.ts);
  const hm = isNaN(d) ? "" : d.toLocaleTimeString("pt-BR", { timeZone: "America/Sao_Paulo", hour: "2-digit", minute: "2-digit" });
  const kind = it.kind === "image" ? "Imagem" : it.kind === "file" ? "Arquivo" : "Texto";
  return `${kind} · ${hm}`;
}

function render() {
  const ul = $("list");
  ul.textContent = "";
  $("empty").hidden = items.length > 0;
  items.forEach((it, i) => {
    const li = document.createElement("li");
    li.className = "qp-item";
    li.setAttribute("role", "option");
    li.setAttribute("aria-selected", String(i === sel));
    const ico = document.createElement("div");
    ico.className = "qp-ico";
    if (it.kind === "image") {
      const cached = thumbs.get(it.id);
      if (cached) {
        const img = document.createElement("img");
        img.src = cached;
        img.alt = "";
        ico.append(img);
      } else {
        ico.textContent = "IMG";
        rpc("thumb", { id: it.id }).then((u) => {
          if (u) { thumbs.set(it.id, u); render(); }
        }).catch(() => {});
      }
    } else ico.textContent = it.kind === "file" ? "ARQ" : "Aa";
    const txt = document.createElement("div");
    txt.className = "qp-txt";
    const m = document.createElement("div");
    m.className = "qp-main";
    m.textContent = label(it);
    const s = document.createElement("div");
    s.className = "qp-sub";
    s.textContent = sub(it);
    txt.append(m, s);
    const pin = document.createElement("span");
    pin.className = "qp-pin";
    pin.textContent = it.pinned ? "Fixado" : "";
    li.append(ico, txt, pin);
    li.addEventListener("click", () => choose(i, true));
    ul.append(li);
  });
  const cur = ul.children[sel];
  if (cur) cur.scrollIntoView({ block: "nearest" });
}

async function load(keep) {
  try {
    items = await rpc("history", { query: $("q").value.trim() });
  } catch (_) { items = []; }
  if (!keep || sel >= items.length) sel = 0;
  render();
}

async function choose(i, paste) {
  const it = items[i];
  if (!it) return;
  try {
    await rpc("choose", { id: it.id, paste });
  } catch (_) { return; }
  invoke("popup_close");
}

async function act(cmd, extra) {
  const it = items[sel];
  if (!it) return;
  try { await rpc(cmd, { id: it.id, ...extra }); } catch (_) {}
  load(true);
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") { e.preventDefault(); invoke("popup_close"); }
  else if (e.key === "ArrowDown") { e.preventDefault(); sel = Math.min(sel + 1, items.length - 1); render(); }
  else if (e.key === "ArrowUp") { e.preventDefault(); sel = Math.max(sel - 1, 0); render(); }
  else if (e.key === "Enter") { e.preventDefault(); choose(sel, !e.shiftKey); }
  else if (e.key === "Delete" && !$("q").value) { e.preventDefault(); act("delete"); }
  else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") {
    e.preventDefault();
    const it = items[sel];
    if (it) act("pin", { pinned: !it.pinned });
  }
});
$("q").addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(() => load(false), 120); });
listen("popup", (e) => { if (e.payload && e.payload.type === "history") load(true); });
$("q").focus();
load(false);
