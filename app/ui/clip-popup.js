"use strict";
// Lista rápida da área de transferência. Conversa com o app principal por `popup_rpc`.
// O conteúdo copiado entra sempre por textContent: nunca vira HTML.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const rpc = (cmd, args = {}) => invoke("popup_rpc", { cmd, args });
const $ = (id) => document.getElementById(id);

let items = [];
let sel = 0;
const PAGE = 6;
let timer = null;
const thumbs = new Map();
// Ids cujo thumb já foi pedido (inclui resposta nula): cada miniatura é pedida uma vez só.
const asked = new Set();
const waiting = [];
let inFlight = 0;
let failed = false;
const MAX_FLIGHT = 1; // o app responde em fila: com 1 pendente, Enter espera no máximo uma miniatura

function pumpThumbs() {
  while (inFlight < MAX_FLIGHT && waiting.length) {
    const id = waiting.shift();
    inFlight++;
    rpc("thumb", { id }).then((u) => {
      if (!u) return;
      thumbs.set(id, u);
      // troca só o ícone daquela linha; a lista não é redesenhada
      const li = $("list").querySelector(`[data-id="${CSS.escape(id)}"] .qp-ico`);
      if (li) { li.textContent = ""; const img = document.createElement("img"); img.src = u; img.alt = ""; li.append(img); }
    }).catch(() => {}).finally(() => { inFlight--; pumpThumbs(); });
  }
}
function wantThumb(id) {
  if (asked.has(id)) return;
  asked.add(id);
  waiting.push(id);
  pumpThumbs();
}

const PREFIX = { image: "Imagem", file: "Arquivo" };
/** Texto da linha, já com o trecho da busca marcado (nós de texto e <mark>). */
function label(it) {
  const flat = (v) => (v || "").replace(/\s+/g, " ").trim();
  const full = it.kind === "image" ? PREFIX.image + (it.ocr ? ": " + flat(it.ocr) : "")
    : it.kind === "file" ? it.name || PREFIX.file
    : flat(it.text) || "(vazio)";
  return HL.marked(document, HL.snippet(full, $("q").value, 160));
}
function sub(it) {
  const d = new Date(it.ts);
  const hm = isNaN(d) ? "" : d.toLocaleTimeString("pt-BR", { timeZone: "America/Sao_Paulo", hour: "2-digit", minute: "2-digit" });
  const kind = PREFIX[it.kind] || "Texto";
  return `${kind} · ${hm}`;
}

function render() {
  const ul = $("list");
  ul.textContent = "";
  $("empty").hidden = items.length > 0;
  $("empty").textContent = failed ? "Não deu para ler o histórico." : "Nada por aqui ainda.";
  items.forEach((it, i) => {
    const li = document.createElement("li");
    li.className = "qp-item";
    li.dataset.id = it.id;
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
        wantThumb(it.id);
      }
    } else ico.textContent = it.kind === "file" ? "ARQ" : "Aa";
    const txt = document.createElement("div");
    txt.className = "qp-txt";
    const m = document.createElement("div");
    m.className = "qp-main";
    m.append(...label(it));
    const s = document.createElement("div");
    s.className = "qp-sub";
    s.textContent = sub(it);
    txt.append(m, s);
    const acts = document.createElement("div");
    acts.className = "qp-acts";
    if (i < 9) {
      const n = document.createElement("kbd");
      n.textContent = `Alt+${i + 1}`;
      acts.append(n);
    }
    const pin = rowBtn("pin", it.pinned ? "Desafixar" : "Fixar", () => act("pin", it.id, { pinned: !it.pinned }));
    pin.setAttribute("aria-pressed", String(!!it.pinned));
    acts.append(pin, rowBtn("trash", "Apagar", () => act("delete", it.id)));
    li.append(ico, txt, acts);
    li.addEventListener("click", () => choose(i, true));
    ul.append(li);
  });
  ul.children[sel]?.scrollIntoView({ block: "nearest" });
}

const ICONS = {
  pin: "M9 4h6l-1 6 3 3v1.5H7V13l3-3zM12 14.5V21",
  trash: "M4 7h16M10 11v6M14 11v6M6 7l1 12.5A1.5 1.5 0 0 0 8.5 21h7a1.5 1.5 0 0 0 1.5-1.5L18 7M9 7V4.5h6V7",
};
/** Botão de uma linha, só para o mouse: não tira o foco da busca (no teclado há Ctrl+P e Del). */
function rowBtn(icon, name, fn) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "qp-btn";
  b.tabIndex = -1;
  b.title = name;
  b.setAttribute("aria-label", name);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", ICONS[icon]);
  svg.append(p);
  b.append(svg);
  b.addEventListener("mousedown", (e) => e.preventDefault());
  b.addEventListener("click", (e) => { e.stopPropagation(); fn(); });
  return b;
}

/** Muda a seleção sem redesenhar a lista. */
function select(i) {
  const rows = $("list").children;
  rows[sel]?.setAttribute("aria-selected", "false");
  sel = Math.max(0, Math.min(i, items.length - 1));
  rows[sel]?.setAttribute("aria-selected", "true");
  rows[sel]?.scrollIntoView({ block: "nearest" });
}

let seq = 0;
/** `keep`: mantém a seleção no mesmo item (a lista pode ter mudado de ordem). */
async function load(keep) {
  const mine = ++seq;
  let got = [], bad = false;
  try {
    got = await rpc("history", { query: $("q").value.trim() });
  } catch (_) { bad = true; }
  if (mine !== seq) return; // chegou depois de uma busca mais nova
  const id = keep ? items[sel]?.id : null;
  items = got;
  failed = bad;
  const at = id ? items.findIndex((x) => x.id === id) : 0;
  sel = at >= 0 ? at : Math.max(0, Math.min(sel, items.length - 1));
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

async function act(cmd, id, extra) {
  if (!id) return;
  try { await rpc(cmd, { id, ...extra }); } catch (_) {}
  load(true);
}

document.addEventListener("keydown", (e) => {
  const q = $("q"), ctrl = e.ctrlKey || e.metaKey, it = items[sel];
  const go = (i) => { e.preventDefault(); select(i); };
  if (e.key === "Escape") {
    e.preventDefault();
    if (!q.value) return invoke("popup_close");
    q.value = "";
    clearTimeout(timer);
    load(false);
  }
  else if (e.key === "ArrowDown") go(sel + 1);
  else if (e.key === "ArrowUp") go(sel - 1);
  else if (e.key === "PageDown") go(sel + PAGE);
  else if (e.key === "PageUp") go(sel - PAGE);
  else if (ctrl && e.key === "Home") go(0);
  else if (ctrl && e.key === "End") go(items.length - 1);
  else if (e.altKey && !ctrl && /^Digit[1-9]$/.test(e.code)) { e.preventDefault(); choose(+e.code.slice(5) - 1, true); }
  else if (e.key === "Enter") { e.preventDefault(); choose(sel, !e.shiftKey); }
  else if (e.key === "Delete" && !q.value) { e.preventDefault(); act("delete", it?.id); }
  else if (ctrl && e.key.toLowerCase() === "p") { e.preventDefault(); act("pin", it?.id, { pinned: !it?.pinned }); }
});
$("q").addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(() => load(false), 120); });
listen("popup", (e) => { if (e.payload && e.payload.type === "history") load(true); });
$("q").focus();
load(false);
