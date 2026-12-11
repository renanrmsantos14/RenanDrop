"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const ROUTES = { lan: "Rede local", tailnet: "Tailscale", local: "Neste PC", internet: "Internet" };
const STATES = {
  queued: "Na fila", connecting: "Conectando", waiting: "Aguardando o aceite", sending: "Enviando",
  receiving: "Recebendo", retrying: "Tentando de novo", done: "Concluído", failed: "Falhou",
  cancelled: "Cancelado", declined: "Recusado",
};
const TAILSCALE = {
  ok: "",
  missing: "Tailscale não encontrado: o app funciona só na rede local.",
  disconnected: "Tailscale desconectado: só a rede local por enquanto.",
  off: "Tailscale desligado nas configurações.",
};

const S = {
  snap: null,
  staged: [], // itens do painel "Enviar para…"
  targets: new Set(),
  menu: null, // { id, x, y, alignRight } do aparelho; ou { kind: "send", x, y, alignRight }
  dropId: null, // cartão sob o arraste (sobrevive ao redesenho da grade)
  drawer: null, // { draft, saving }
  modals: [], // { key, node, onOutside }
};

/* ---------- ícones ---------- */
const ICONS = {
  laptop: '<rect x="4" y="5" width="16" height="11" rx="2"/><path d="M2 19h20"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  more: '<circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/>',
  up: '<path d="M12 19V6M6 11l6-6 6 6"/>',
  down: '<path d="M12 5v13M6 13l6 6 6-6"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7"/>',
};
function icon(name) {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  s.innerHTML = ICONS[name];
  return s;
}

/* ---------- utilidades ---------- */
const fill = (el, ...kids) => el.replaceChildren(...kids.flat(Infinity).filter((k) => k != null && k !== false));

function fmtShort(ms) {
  return new Intl.DateTimeFormat("pt-BR", { timeZone: SP, day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ms)).replace(",", "");
}

function toast(msg, bad = false) {
  const t = h("div", { class: "toast" + (bad ? " bad" : ""), text: msg });
  $("toasts").append(t);
  setTimeout(() => t.remove(), bad ? 6000 : 3200);
}
async function call(cmd, args) {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    toast(String(e), true);
    return undefined;
  }
}
/** Reconstrói um container mantendo o foco no mesmo controle (por posição). */
function keepFocus(box, redraw) {
  const items = () => [...box.querySelectorAll("input, button, select, [tabindex='0']")];
  const idx = box.contains(document.activeElement) ? items().indexOf(document.activeElement) : -1;
  redraw();
  if (idx >= 0) items()[idx]?.focus();
}
const raf = (() => {
  let q = new Set(), on = false;
  return (fn) => {
    q.add(fn);
    if (on) return;
    on = true;
    requestAnimationFrame(() => { const l = [...q]; q = new Set(); on = false; l.forEach((f) => f()); });
  };
})();

/* ---------- carga e eventos ---------- */
async function load() {
  const snap = await call("snapshot");
  if (!snap) return;
  S.snap = snap;
  applyTheme(snap.settings.theme);
  markUpdate();
  showVersion(snap.version);
  renderAll();
  renderFilters();
  fetchClipState();
  fetchClip();
  // Itens entregues na abertura primeiro; o pedido de pareamento pendente fica por cima.
  await pullStaged();
  for (const ev of snap.pending) openPrompt(ev);
}
async function pullStaged() {
  const paths = await call("take_staged");
  if (paths?.length) { paths.forEach(addStaged); openSendPanel(); }
}
async function refreshPeers() {
  const s = await call("snapshot");
  if (!s || !S.snap) return;
  S.snap.peers = s.peers;
  S.snap.tailscale = s.tailscale;
  fetchClipState();
  raf(renderPeers);
  raf(renderSend);
  raf(drawMenu);
}
async function refreshHistory() {
  const s = await call("snapshot");
  if (!s || !S.snap) return;
  S.snap.history = s.history;
  S.snap.settings = s.settings;
  raf(renderRecent);
}

function upsertTransfer(t) {
  const list = S.snap.transfers;
  const i = list.findIndex((x) => x.id === t.id);
  if (i >= 0) list[i] = t; else list.push(t);
}

listen("rd", ({ payload: ev }) => {
  if (!S.snap) return;
  switch (ev.type) {
    case "peers": refreshPeers(); break;
    case "transfer": {
      const wasFinished = S.snap.transfers.find((x) => x.id === ev.id)?.finished;
      upsertTransfer(ev);
      if (ev.dir === "recv" && ev.state !== "waiting") closeModal("offer-" + ev.id);
      liveRender();
      if (ev.finished && !wasFinished) refreshHistory();
      break;
    }
    case "settings": refreshHistory(); break;
    case "clip_ocr": CLIP.reading = ev.id; fetchClip(); break;
    case "clip_history": fetchClip(); break;
    case "clip_state": fetchClipState(); break;
    case "update": S.snap.update = ev.update; markUpdate(); if (S.drawer) drawDrawer(); break;
    case "pair_prompt": case "offer": openPrompt(ev); break;
    case "pair_done":
      closeModal("pair");
      toast(ev.ok ? `Pareado com ${ev.peer_name}` : `Pareamento não concluído${ev.error ? `: ${ev.error}` : ""}`, !ev.ok);
      refreshPeers().then(() => { if (ev.ok) fetchClipState(); });
      break;
    case "notice": toast(ev.message); break;
    case "drag": onDrag(ev); break;
    case "drop": onDrop(ev); break;
    case "staged": pullStaged(); break;
  }
});

/* ---------- arrastar até o cartão ---------- */
/** Aparelho pareado e online sob o ponto (x, y) da janela, se houver. */
function peerAt(x, y) {
  if (typeof x !== "number" || typeof y !== "number") return null;
  const id = document.elementFromPoint(x, y)?.closest?.("[data-peer]")?.dataset.peer;
  const p = id && pairedPeers().find((q) => q.id === id);
  return p && p.online ? p : null;
}
function markDrop(id) {
  S.dropId = id || null;
  for (const c of $("grid").querySelectorAll("[data-peer]")) c.classList.toggle("drop-target", c.dataset.peer === id);
}
function onDrag(ev) {
  if (!ev.over) S.dropId = null;
  document.body.classList.toggle("dragging", !!ev.over);
  markDrop(ev.over && !S.modals.length ? peerAt(ev.x, ev.y)?.id : null);
}
function onDrop(ev) {
  const target = S.modals.length || S.drawer ? null : peerAt(ev.x, ev.y);
  onDrag({ over: false });
  if (target) sendTo([target.id], ev.paths);
  else { ev.paths.forEach(addStaged); openSendPanel(); }
}

/* ---------- itens preparados e envio ---------- */
function addStaged(path) {
  if (!S.staged.includes(path)) S.staged.push(path);
  const online = pairedPeers().filter((p) => p.online);
  if (online.length === 1) S.targets.add(online[0].id);
}
const pairedPeers = () => (S.snap?.peers || []).filter((p) => p.paired);

async function sendTo(ids, paths) {
  if (!ids.length || !paths.length) return false;
  const r = await call("send", { peerIds: ids, paths });
  if (!r) return false;
  toast(ids.length > 1 ? `Na fila para ${ids.length} aparelhos` : "Na fila");
  return true;
}
async function pickFor(p, folder) {
  const paths = await call("pick_paths", { folder });
  if (paths?.length) sendTo([p.id], paths);
}

/* ---------- renderização ---------- */
function renderAll() {
  $("me").textContent = `${S.snap.settings.device_name} · ${S.snap.port}`;
  renderPeers(); renderRecent();
}

// Com o botão do mouse apertado, adia o redesenho vindo do progresso (a cada 250 ms): trocar o
// botão entre o mousedown e o mouseup faria o clique se perder.
let held = false, late = false;
document.addEventListener("mousedown", (e) => { held = !!e.target.closest?.("#grid, #recent"); }, true);
document.addEventListener("mouseup", () => {
  held = false;
  if (late) { late = false; setTimeout(() => S.snap && liveRender(), 0); }
}, true);
function liveRender() {
  if (held) { late = true; return; }
  raf(renderPeers); raf(renderRecent);
}

const activeOf = (p) => S.snap.transfers.find((t) => !t.finished && t.peer_id === p.id);
const pct = (t) => (t.total ? Math.min(100, (t.bytes / t.total) * 100) : t.finished && t.state === "done" ? 100 : 0);

function peerState(p) {
  const t = p.paired && p.online ? activeOf(p) : null;
  if (t) return t.state === "sending" || t.state === "receiving" ? `${t.dir === "send" ? "Enviando" : "Recebendo"} ${Math.round(pct(t))}%` : STATES[t.state] || "Em andamento";
  if (!p.online) return "Fora da rede";
  return p.paired ? "Pronto" : "Não pareado";
}

function peerCard(p) {
  const canSend = p.paired && p.online;
  const props = {
    class: "device" + (canSend ? " go send" : "") + (p.online ? "" : " off") + (S.dropId === p.id ? " drop-target" : ""),
    "data-peer": p.id, title: p.online ? [ROUTES[p.route], p.addr].filter(Boolean).join(" · ") : "Aparelho fora da rede",
  };
  // O clique do cartão é um <button> que o cobre; ⋯ e Parear ficam ao lado dele, nunca dentro.
  let main = null;
  if (canSend) {
    main = h("button", { class: "card-main", "aria-label": `Enviar para ${p.name}`, onclick: () => pickFor(p, false) });
  } else if (!p.paired && p.online) {
    props.class += " go";
    main = h("button", { class: "card-main", "aria-label": `Parear com ${p.name}`, onclick: () => call("pair", { peerId: p.id }) });
  }
  props.oncontextmenu = (e) => {
    e.preventDefault();
    // Menu de contexto pelo teclado (Shift+F10) vem sem posição: ancora no cartão.
    if (!e.clientX && !e.clientY) { const r = e.currentTarget.getBoundingClientRect(); openMenu(p, r.left + r.width / 2, r.top + r.height / 2); }
    else openMenu(p, e.clientX, e.clientY);
  };
  const open = S.menu?.id === p.id;
  return h("div", props,
    main,
    h("div", { class: "avatar" }, icon("laptop")),
    h("div", { class: "name", text: p.name }),
    h("div", { class: "state" }, h("span", { class: "dot" + (p.online ? " on" : "") }), h("span", { text: peerState(p) })),
    p.paired ? clipSwitch(p) : null,
    !p.paired ? h("button", { class: "btn small primary go-btn", text: "Parear", disabled: !p.online, onclick: (e) => { e.stopPropagation(); call("pair", { peerId: p.id }); } }) : null,
    h("button", {
      class: "icon-btn more", "aria-label": `Mais opções de ${p.name}`, "aria-haspopup": "menu", "aria-expanded": String(open),
      onclick: (e) => { e.stopPropagation(); if (S.menu?.id === p.id) closeMenu(); else { const r = e.currentTarget.getBoundingClientRect(); openMenu(p, r.right, r.bottom + 4, true); } },
    }, icon("more")));
}

/** Interruptor "área de transferência" do aparelho: valem os dois lados; desligar derruba o canal na hora. */
function clipSwitch(p) {
  const dev = CLIP.state?.devices?.find((d) => d.id === p.id);
  const st = CLIP.state?.state;
  const usable = !!dev && clipOn();
  const on = !!dev?.on;
  const note = !CLIP.state ? "" : !usable ? "Indisponível" : st === "paused" ? "Pausada" : on ? (dev.connected ? "Ligada" : "Ligada, sem conexão") : "Desligada";
  return h("button", {
    class: "clip-sw", type: "button", role: "switch", "aria-checked": String(on), disabled: !usable,
    "aria-label": `Área de transferência com ${p.name}: ${note || "carregando"}`, title: note ? `Área de transferência: ${note.toLowerCase()}` : "",
    onclick: async (e) => {
      e.stopPropagation();
      dev.on = !on; renderPeers();
      await call("clip_device", { id: p.id, on: !on });
      fetchClipState();
    },
  }, h("span", { text: "Área de transferência" }), h("span", { class: "tog", "aria-hidden": "true" }));
}

function addCard() {
  return h("div", {
    class: "device add go", role: "button", tabindex: "0", "aria-label": "Parear ou adicionar aparelho por nome ou IP",
    onclick: addDialog,
    onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); addDialog(); } },
  },
    h("div", { class: "avatar" }, icon("plus")),
    h("div", { class: "name", text: "Parear" }),
    h("div", { class: "state" }, h("span", { text: "adicionar por nome ou IP" })));
}

function renderPeers() {
  const s = S.snap;
  const paired = s.peers.filter((p) => p.paired);
  const found = s.peers.filter((p) => !p.paired);
  keepFocus($("grid"), () => fill($("grid"), paired.map(peerCard), found.map(peerCard), addCard()));
  const tsText = TAILSCALE[s.tailscale] || "";
  $("chip-ts").textContent = "Só rede local";
  $("chip-ts").title = tsText;
  $("chip-ts").hidden = !tsText;
  const empty = !s.peers.length;
  $("empty-state").hidden = !empty;
  $("grid").hidden = empty;
  $("lead").hidden = !paired.length;
  if (S.menu?.id && !S.snap.peers.some((p) => p.id === S.menu.id)) closeMenu();
}

/* ---------- menu do aparelho ---------- */
function openMenu(p, x, y, alignRight) {
  S.menu = { id: p.id, x, y, alignRight };
  renderPeers();
  drawMenu();
  $("menu-host").querySelector("button:not(:disabled)")?.focus();
}
function closeMenu(restore) {
  if (!S.menu) return;
  const { id, kind } = S.menu;
  S.menu = null;
  $("menu-host").replaceChildren();
  renderPeers();
  if (restore && kind === "send") $("btn-send").focus();
  else if (restore) $("grid").querySelector(`[data-peer="${CSS.escape(id)}"] .more`)?.focus();
}
const effectiveAuto = (p) => (p.auto_accept ?? S.snap.settings.auto_accept);

/** Menu do botão "Enviar…" do cabeçalho: escolher arquivos ou uma pasta sem arrastar. */
function openSendMenu() {
  if (S.menu?.kind === "send") return closeMenu();
  const r = $("btn-send").getBoundingClientRect();
  S.menu = { kind: "send", x: r.right, y: r.bottom + 4, alignRight: true };
  renderPeers();
  drawMenu();
  $("menu-host").querySelector("button:not(:disabled)")?.focus();
}
async function pickToSend(folder) {
  closeMenu();
  const paths = await call("pick_paths", { folder });
  if (paths?.length) { paths.forEach(addStaged); openSendPanel(); }
}

function drawMenu() {
  const host = $("menu-host");
  $("btn-send").setAttribute("aria-expanded", String(S.menu?.kind === "send"));
  if (S.menu?.kind === "send") {
    const m = h("div", { class: "menu narrow", role: "menu", "aria-label": "Enviar" },
      h("button", { role: "menuitem", text: "Arquivos…", onclick: () => pickToSend(false) }),
      h("button", { role: "menuitem", text: "Pasta…", onclick: () => pickToSend(true) }));
    host.replaceChildren(m);
    placeMenu(m);
    return;
  }
  const p = S.menu && S.snap.peers.find((q) => q.id === S.menu.id);
  if (!p) { host.replaceChildren(); return; }
  const idx = host.contains(document.activeElement) ? [...host.querySelectorAll("button")].indexOf(document.activeElement) : -1;
  const sw = (label, on, fn) => h("button", { role: "menuitemcheckbox", "aria-checked": String(on), onclick: fn }, h("span", { text: label }), h("span", { class: "tog" }));
  const items = [];
  if (p.paired) {
    items.push(
      h("button", { role: "menuitem", disabled: !p.online, text: "Enviar pasta…", onclick: () => { closeMenu(); pickFor(p, true); } }),
      h("button", { role: "menuitem", text: "Renomear…", onclick: () => renameDialog(p) }),
      h("hr"),
      sw("Aceitar sem perguntar", effectiveAuto(p), () => setAuto(p, !effectiveAuto(p))),
      sw("Pode navegar nas pastas liberadas", p.can_browse, () => browseToggle(p)),
      h("hr"),
      h("button", { class: "danger", role: "menuitem", text: "Revogar pareamento…", onclick: () => revokeDialog(p) }));
  } else {
    items.push(h("button", { role: "menuitem", text: "Renomear…", onclick: () => renameDialog(p) }));
  }
  if (p.manual) {
    if (!p.paired) items.push(h("hr"));
    items.push(h("button", { role: "menuitem", text: "Remover da lista", onclick: async () => { closeMenu(); await call("forget_remote", { id: p.id }); refreshPeers(); } }));
  }
  const m = h("div", { class: "menu", role: "menu", "aria-label": `Opções de ${p.name}` }, items);
  host.replaceChildren(m);
  placeMenu(m);
  if (idx >= 0) m.querySelectorAll("button")[idx]?.focus();
}
function placeMenu(m) {
  const r = m.getBoundingClientRect();
  m.style.left = Math.max(8, Math.min(S.menu.x - (S.menu.alignRight ? r.width : 0), innerWidth - r.width - 8)) + "px";
  m.style.top = Math.max(8, Math.min(S.menu.y, innerHeight - r.height - 8)) + "px";
}
/** Ligar pede confirmação (dá acesso de leitura); desligar é imediato. */
function browseToggle(p) {
  const set = async (value) => {
    if ((await call("set_peer_browse", { id: p.id, value })) === undefined) return;
    toast(value ? `${p.name} pode navegar nas pastas liberadas` : `${p.name} não navega mais nas pastas`);
    refreshPeers();
  };
  closeMenu();
  if (p.can_browse) return set(false);
  const n = S.snap.settings.shared_dirs.length;
  const what =
    n === 0 ? "das pastas que você liberar em Configurações (nenhuma por enquanto)"
    : n === 1 ? "da pasta liberada em Configurações"
    : `das ${n} pastas liberadas em Configurações`;
  openModal("browse",
    modal(`Deixar ${p.name} navegar?`, h("p", { text: `Esse aparelho vai poder ver e baixar arquivos ${what}. Só leitura: nada é apagado nem alterado. Dá para desligar a qualquer momento.` }),
      [h("button", { class: "btn", text: "Cancelar", onclick: () => closeModal("browse") }), h("button", { class: "btn primary", text: "Permitir", onclick: () => { closeModal("browse"); set(true); } })]),
    () => closeModal("browse"));
}
/** Ligado grava true; desligado grava false (nunca volta a null: o valor mostrado é o que vale). */
async function setAuto(p, value) {
  p.auto_accept = value;
  drawMenu();
  await call("set_peer_auto_accept", { id: p.id, value });
  refreshPeers();
}

/* ---------- Lista única: copiados + arquivos ---------- */
const PAGE = 50, MAX_CLIP = 500;
const FILTERS = [["all", "Tudo"], ["copied", "Copiados"], ["files", "Arquivos"]];
const CLIP = { state: null, items: [], filter: "all", q: "", limit: PAGE, shown: PAGE, loading: true, error: null, seq: 0, reading: null, thumbs: new Map(), thumbBusy: new Set() };
ICONS.copy = '<rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6.5A2.5 2.5 0 0 0 13.5 4h-7A2.5 2.5 0 0 0 4 6.5v7A2.5 2.5 0 0 0 6.5 16H8"/>';
ICONS.pin = '<path d="M9 4h6l-1 6 3 3v1.5H7V13l3-3z"/><path d="M12 14.5V21"/>';
ICONS.trash = '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12.5A1.5 1.5 0 0 0 8.5 21h7a1.5 1.5 0 0 0 1.5-1.5L18 7M9 7V4.5h6V7"/>';
ICONS.text = '<path d="M5 6h14M12 6v13M9 19h6"/>';
ICONS.file = '<path d="M7 3h7l5 5v11.5A1.5 1.5 0 0 1 17.5 21h-10A1.5 1.5 0 0 1 6 19.5v-15A1.5 1.5 0 0 1 7.5 3z"/><path d="M14 3v5h5"/>';
ICONS.image = '<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><circle cx="9" cy="10.5" r="1.6"/><path d="M4 17l5-4.5 4 3.5 3-2.5 4 3.5"/>';
ICONS.search = '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4 4"/>';
ICONS.alert = '<path d="M12 4l9 16H3z"/><path d="M12 10v4.5M12 17.5v.01"/>';

const fold = (s) => String(s || "").normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const clipOn = () => !["off", "error"].includes(CLIP.state?.state);

async function fetchClipState() {
  try { CLIP.state = await invoke("clip_state"); } catch (e) { CLIP.state = { state: "error", error: String(e), devices: [] }; }
  trackLegacy();
  raf(renderPeers); raf(renderRecent);
}
async function fetchClip() {
  const seq = ++CLIP.seq;
  try {
    const items = await invoke("clip_history", { query: CLIP.q, kind: CLIP.filter === "files" ? "file" : "", limit: CLIP.limit });
    if (seq !== CLIP.seq) return;
    CLIP.items = items || [];
    CLIP.error = null;
  } catch (e) {
    if (seq !== CLIP.seq) return;
    CLIP.error = String(e);
  }
  CLIP.loading = false;
  raf(renderRecent);
}
const retryClip = async () => {
  if (clipOn()) { CLIP.loading = true; CLIP.error = null; renderRecent(); return fetchClip(); }
  await call("clip_retry");
  await fetchClipState();
  fetchClip();
};

const isToday = (ms) => { const f = (d) => new Intl.DateTimeFormat("pt-BR", { timeZone: SP, dateStyle: "short" }).format(d); return f(new Date(ms)) === f(new Date()); };
const fmtWhen = (ms) => (isToday(ms) ? new Intl.DateTimeFormat("pt-BR", { timeZone: SP, hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ms)) : fmtShort(ms));
const originName = (o) => (!o || o === S.snap.id ? "Este aparelho" : S.snap.peers.find((p) => p.id === o)?.name || (/^[0-9a-f]{16,}$/i.test(o) ? "Outro aparelho" : o));

/** Linhas em ordem: transferências em andamento, fixados, depois por hora. */
function buildRows() {
  const f = CLIP.filter, q = fold(CLIP.q.trim());
  const live = [...S.snap.transfers].filter((t) => !t.finished || (t.dir === "send" && t.state !== "done" && !t.id.startsWith("p")))
    .sort((a, b) => Number(a.finished) - Number(b.finished) || b.started - a.started);
  const twin = (e) => live.some((t) => t.finished && t.dir === e.dir && t.peer_name === e.peer && t.summary === e.summary && t.state === e.status);
  const hit = (...v) => !q || fold(v.join(" ")).includes(q);
  const rows = [];
  if (f !== "copied") {
    for (const t of live) if (hit(t.summary, t.peer_name)) rows.push({ k: "t", t, ts: t.started, top: 2 });
    for (const e of S.snap.history) if (!twin(e) && hit(e.summary, e.peer)) rows.push({ k: "h", e, ts: e.ts, top: 0 });
  }
  for (const it of CLIP.items) rows.push({ k: "c", it, ts: it.ts, top: it.pinned ? 1 : 0 });
  return rows.sort((a, b) => b.top - a.top || b.ts - a.ts);
}

const tile = (name, extra) => h("div", { class: "tile" + (extra ? " " + extra : "") }, icon(name));
function thumbTile(it) {
  const t = h("div", { class: "tile img", "data-thumb": it.id }, icon("image"));
  const url = CLIP.thumbs.get(it.id);
  if (url) { const i = h("img", { alt: "", src: url, loading: "lazy" }); t.replaceChildren(i); }
  else thumbObserver?.observe(t);
  return t;
}
const thumbObserver = typeof IntersectionObserver === "function" ? new IntersectionObserver((es) => {
  for (const e of es) {
    if (!e.isIntersecting) continue;
    thumbObserver.unobserve(e.target);
    const id = e.target.dataset.thumb;
    if (!id || CLIP.thumbs.has(id) || CLIP.thumbBusy.has(id)) continue;
    CLIP.thumbBusy.add(id);
    invoke("clip_thumb", { id }).then((u) => {
      CLIP.thumbBusy.delete(id);
      if (!u) return;
      CLIP.thumbs.set(id, u);
      const node = document.querySelector(`[data-thumb="${CSS.escape(id)}"]`);
      if (node) node.replaceChildren(h("img", { alt: "", src: u }));
    }).catch(() => CLIP.thumbBusy.delete(id));
  }
}, { root: null, rootMargin: "200px" }) : null;

/** Trecho do texto lido na imagem em volta do termo buscado. */
function ocrSnippet(it) {
  const q = fold(CLIP.q.trim());
  if (!q || !it.ocr) return "";
  const flat = it.ocr.replace(/\s+/g, " ");
  const i = fold(flat).indexOf(q);
  if (i < 0) return "";
  const a = Math.max(0, i - 30);
  return (a ? "…" : "") + flat.slice(a, i + q.length + 50).trim() + (flat.length > i + q.length + 50 ? "…" : "");
}

/** Situação da leitura do texto de uma imagem, enquanto não termina. */
function ocrStatus(it) {
  const o = CLIP.state?.ocr;
  if (it.kind !== "image" || it.ocr != null || !o?.enabled || !o.available) return "";
  return CLIP.reading === it.id ? "Lendo o texto…" : "Na fila para ler o texto";
}
async function copyItem(id) {
  if ((await call("clip_copy", { id })) !== undefined) toast("Copiado");
  fetchClip();
}
async function deleteItem(id) {
  CLIP.items = CLIP.items.filter((x) => x.id !== id);
  renderRecent();
  await call("clip_delete", { id });
  fetchClip();
}
const clipRows = () => [...$("recent").querySelectorAll(".item.clip")];

function clipRow(it) {
  const kindIcon = it.kind === "file" ? "file" : "text";
  const title = it.kind === "text" ? (it.text || "").replace(/\s+/g, " ").trim().slice(0, 240) || "(vazio)" : it.kind === "image" ? (it.name || "Imagem") : (it.name || "Arquivo");
  const bits = [originName(it.origin), fmtWhen(it.ts)];
  if (it.kind !== "text" && it.size) bits.push(fmtBytes(it.size));
  const reading = ocrStatus(it);
  if (reading) bits.push(reading);
  const snip = it.kind === "image" ? ocrSnippet(it) : "";
  const act = (name, label, fn, on) => h("button", { class: "icon-btn" + (on ? " on" : ""), "aria-label": label, title: label, "aria-pressed": on == null ? null : String(on), onclick: fn }, icon(name));
  return h("div", { class: "item clip" + (it.pinned ? " pinned" : ""), "data-id": it.id, tabindex: "-1", role: "group", "aria-label": `${title.slice(0, 80)}. Enter copia, Delete apaga` },
    it.kind === "image" ? thumbTile(it) : tile(kindIcon),
    h("div", { class: "grow" },
      h("div", { class: "title" + (it.kind === "text" ? " clamp" : ""), text: title }),
      snip ? h("div", { class: "ocr", text: "Texto na imagem: " + snip }) : null,
      h("div", { class: "sub" }, h("span", { class: "sub-text", text: bits.join(" · ") }), it.pinned ? h("span", { class: "pill", text: "Fixado" }) : null)),
    h("div", { class: "acts" },
      act("copy", "Copiar", () => copyItem(it.id)),
      act("pin", it.pinned ? "Desafixar" : "Fixar", async () => { await call("clip_pin", { id: it.id, pinned: !it.pinned }); fetchClip(); }, !!it.pinned),
      act("trash", "Apagar", () => deleteItem(it.id))));
}

function recentRow(t) {
  const active = !t.finished;
  const dir = t.dir === "send" ? `Para ${t.peer_name}` : `De ${t.peer_name}`;
  const bits = [dir, `${t.files} ${t.files === 1 ? "arquivo" : "arquivos"}`];
  if (active) {
    bits.push(t.total ? `${fmtBytes(t.bytes)} de ${fmtBytes(t.total)}` : STATES[t.state] || t.state);
    if (t.speed > 0) bits.push(`${fmtBytes(t.speed)}/s`);
  } else {
    bits.push(STATES[t.state] || t.state);
    if (t.total) bits.push(fmtBytes(t.total));
  }
  const btns = [];
  if (active) btns.push(h("button", { class: "link", text: "Cancelar", onclick: () => call("cancel", { id: t.id }) }));
  // Downloads puxados pelo aparelho (id "p…") não se repetem daqui: virariam um envio não pedido.
  if (t.finished && t.dir === "send" && t.state !== "done" && !t.id.startsWith("p")) btns.push(h("button", { class: "link", text: "Tentar de novo", onclick: async () => { if ((await call("retry", { id: t.id })) !== undefined) { S.snap.transfers = S.snap.transfers.filter((x) => x.id !== t.id); renderRecent(); } } }));
  if (t.finished && t.dir === "recv" && t.state === "done" && t.path) btns.push(...openBtns(t.path));
  return h("div", { class: "item", "data-id": t.id },
    tile(t.dir === "send" ? "up" : "down", "xfer"),
    h("div", { class: "grow" },
      h("div", { class: "title", text: t.summary || "Transferência", title: t.summary }),
      active || t.error || t.state === "failed" ? h("div", { class: "bar" + (t.state === "failed" ? " bad" : ""), role: "progressbar", "aria-label": "Progresso", "aria-valuenow": String(Math.round(pct(t))), "aria-valuemin": "0", "aria-valuemax": "100" }, h("i", { style: `width:${pct(t)}%` })) : null,
      h("div", { class: "sub" }, h("span", { class: "sub-text", text: bits.join(" · ") }), t.route ? h("span", { class: "pill " + t.route, text: ROUTES[t.route] || t.route }) : null),
      t.error ? h("div", { class: "err", text: t.error }) : null),
    btns.length ? h("div", { class: "acts" }, btns) : null);
}
const openBtns = (path) => [
  h("button", { class: "link", text: "Abrir", onclick: () => call("open_path", { path }) }),
  h("button", { class: "link", text: "Mostrar", onclick: () => call("reveal_path", { path }) }),
];
function historyRow(e) {
  return h("div", { class: "item" },
    tile(e.dir === "send" ? "up" : "down", "xfer"),
    h("div", { class: "grow" },
      h("div", { class: "title", text: e.summary, title: e.summary }),
      h("div", { class: "sub", text: `${e.dir === "send" ? "Para" : "De"} ${e.peer} · ${e.status === "done" ? "" : (STATES[e.status] || e.status) + " · "}${fmtBytes(e.bytes)} · ${fmtWhen(e.ts)}` })),
    e.dir === "recv" && e.status === "done" && e.path ? h("div", { class: "acts" }, openBtns(e.path)) : null);
}

function noticeBox(kind, text, ...btns) {
  return h("div", { class: "notice " + kind, role: kind === "bad" ? "alert" : "status" }, icon(kind === "info" ? "down" : "alert"), h("span", { class: "grow", text }), btns);
}
// No topo, e não com os outros avisos: abaixo da grade de aparelhos ele nasceria fora da tela.
function renderUpdateNotice() {
  const out = [];
  const u = upd();
  // A verificação a cada 6 h não some com o aviso nem empurra a grade.
  if (u.state === "checking") return;
  if (u.state === "available") out.push(noticeBox("info", `Versão ${u.version} disponível.`, h("button", { class: "btn small primary", text: "Atualizar", title: "Baixa, confere a assinatura e reinicia o RenanDrop", onclick: installNow })));
  else if (u.state === "installing") out.push(noticeBox("info", "Baixando a atualização… o RenanDrop reinicia sozinho."));
  else if (u.state === "error" && installAsked) out.push(noticeBox("bad", u.message, h("button", { class: "btn small", text: "Tentar de novo", onclick: retryUpdate })));
  keepFocus($("update-notice"), () => fill($("update-notice"), out));
}
function renderNotices() {
  renderUpdateNotice();
  const st = CLIP.state;
  const out = [];
  if (st) {
    if (st.state === "error") out.push(noticeBox("bad", `A área de transferência não abriu: ${(st.error || "erro desconhecido").replace(/[.\s]+$/, "")}. O envio de arquivos segue funcionando.`, h("button", { class: "btn small", text: "Tentar de novo", onclick: retryClip })));
    else if (st.state === "off") out.push(noticeBox("warn", "A área de transferência está desligada.", h("button", { class: "btn small", text: "Tentar de novo", onclick: retryClip })));
    else if (st.state === "standby" && !st.legacy?.step) out.push(noticeBox("warn", "Em espera: o RenanClip antigo está aberto. A área de transferência volta quando ele fechar; o envio de arquivos segue normal.", st.legacy?.found ? legacyBtn() : null));
    else if (st.state === "paused") out.push(noticeBox("warn", "Pausada: nada é copiado, enviado nem recebido. Use Retomar para voltar."));
    const lg = st.legacy;
    if (lg?.step) out.push(noticeBox("warn", LEGACY_STEPS[lg.step] || "Trazendo o histórico do RenanClip…", h("button", { class: "btn small", text: "Acompanhar", onclick: openLegacyProgress })));
    else if (lg?.found && !lg.imported && ["active", "paused"].includes(st.state)) out.push(noticeBox("warn", "O RenanClip antigo está instalado neste PC. O histórico dele pode vir para cá.", legacyBtn()));
    if (st.warning) out.push(noticeBox("warn", st.warning));
    if (st.hotkey_warning) out.push(noticeBox("warn", `Atalho ${st.hotkey || ""} não registrado: ${st.hotkey_warning}`, h("button", { class: "btn small", text: "Mudar", onclick: openSettings })));
  }
  if (CLIP.error && (CLIP.items.length || S.snap.history.length || S.snap.transfers.length)) out.push(noticeBox("bad", `Não consegui carregar os itens copiados: ${CLIP.error}`, h("button", { class: "btn small", text: "Tentar de novo", onclick: retryClip })));
  keepFocus($("notices"), () => fill($("notices"), out));
}
async function togglePause() {
  const next = CLIP.state?.state !== "paused";
  if ((await call("clip_set_paused", { paused: next })) === undefined && clipOn()) return;
  fetchClipState();
}

/* RenanClip antigo: trazer o histórico e encerrá-lo */
const LEGACY_STEPS = { encerrando: "Encerrando o RenanClip…", copiando: "Copiando o histórico…", conferindo: "Conferindo a cópia…", importando: "Trazendo os itens…", inicio: "Tirando do início automático…" };
let legacyStep = null, legacyNode = null;
const legacyBtn = () => h("button", { class: "btn small primary", text: "Trazer histórico e encerrar o RenanClip", onclick: askLegacy });
const count = (n, one, many) => `${n} ${n === 1 ? one : many}`;

function askLegacy() {
  const close = () => closeModal("legacy");
  openModal("legacy",
    modal("Trazer o histórico e encerrar o RenanClip?",
      h("ol", { class: "steps" },
        h("li", { text: "O RenanClip é encerrado, se estiver aberto." }),
        h("li", { text: "Textos, imagens, arquivos e fixados são copiados para cá. O histórico original não muda, e nada do que vem é enviado a outros aparelhos." }),
        h("li", { text: "O RenanClip deixa de abrir com o sistema. Dá para desfazer nas Configurações." }),
        h("li", { text: "Se algo falhar, nada entra aqui e o RenanClip é reaberto." })),
      [h("button", { class: "btn", text: "Cancelar", onclick: close }), h("button", { class: "btn primary", text: "Trazer e encerrar", onclick: startLegacy })]),
    close);
}
async function startLegacy() {
  closeModal("legacy");
  if ((await call("clip_legacy_import")) === undefined) return;
  // Pode ter acabado antes desta leitura: o resultado aparece do mesmo jeito.
  legacyStep = legacyStep || "encerrando";
  await fetchClipState();
  if (CLIP.state?.legacy?.step) openLegacyProgress();
}
function openLegacyProgress() {
  const steps = Object.keys(LEGACY_STEPS);
  const text = h("p", { role: "status" });
  const fillBar = h("i");
  const close = () => { legacyNode = null; closeModal("legacy"); };
  legacyNode = { update: (s) => { text.textContent = LEGACY_STEPS[s] || ""; fillBar.style.width = `${((steps.indexOf(s) + 1) / steps.length) * 90}%`; } };
  legacyNode.update(CLIP.state?.legacy?.step);
  openModal("legacy", modal("Trazendo o histórico do RenanClip",
    h("div", {}, text, h("div", { class: "bar" }, fillBar), h("p", { class: "hint", text: "Pode fechar esta janela: o trabalho continua." })),
    [h("button", { class: "btn", text: "Fechar", onclick: close })]), close);
}
/** Chamado a cada leitura do estado: acompanha o andamento e mostra o resultado uma vez. */
function trackLegacy() {
  const lg = CLIP.state?.legacy;
  if (!lg) return;
  const was = legacyStep;
  legacyStep = lg.step;
  if (lg.step) { legacyNode?.update(lg.step); return; }
  if (!was) return;
  legacyNode = null;
  if (lg.error) showLegacyError(lg.error);
  else if (lg.result) { fetchClip(); showLegacyResult(lg); }
}
function showLegacyResult(lg) {
  const r = lg.result, close = () => closeModal("legacy");
  const parts = [count(r.trazidos, "item veio", "itens vieram"), count(r.fixados, "fixado", "fixados")];
  if (r.existentes) parts.push(count(r.existentes, "já estava aqui ou já tinha vindo", "já estavam aqui ou já tinham vindo"));
  openModal("legacy", modal("Histórico do RenanClip trazido",
    h("div", {}, h("p", { text: `${parts.join(", ")}.` }),
      lg.warning ? noticeBox("warn", lg.warning) : h("p", { class: "hint", text: "O RenanClip foi encerrado e não abre mais com o sistema. O histórico original continua no lugar." })),
    [lg.can_undo ? h("button", { class: "btn", text: "Voltar ao início automático", onclick: () => { close(); undoLegacy(); } }) : null,
      h("button", { class: "btn primary", text: "Pronto", onclick: close })]), close);
}
function showLegacyError(msg) {
  const close = () => closeModal("legacy");
  openModal("legacy", modal("O histórico não veio", h("p", { role: "alert", text: msg }),
    [h("button", { class: "btn", text: "Fechar", onclick: close }), h("button", { class: "btn primary", text: "Tentar de novo", onclick: startLegacy })]), close);
}
async function undoLegacy() {
  if ((await call("clip_legacy_undo")) === undefined) return;
  toast("O RenanClip volta a abrir com o sistema");
  await fetchClipState();
  if (S.drawer) drawDrawer();
}
/** Nas Configurações: o caminho de volta do início automático. */
const legacyUndoBlock = () => CLIP.state?.legacy?.can_undo ? h("div", { class: "field" }, h("span", { class: "label", text: "RenanClip antigo" }),
  h("button", { class: "btn", text: "Voltar ao início automático", onclick: undoLegacy }),
  h("p", { class: "hint", text: "O RenanClip saiu do início automático quando o histórico veio. Com os dois abertos, a área de transferência daqui fica em espera." })) : null;

function emptyBox() {
  const q = CLIP.q.trim();
  if (CLIP.error) return h("div", { class: "empty-list", role: "alert" }, icon("alert"), h("h3", { text: "Não consegui carregar a lista" }), h("p", { text: CLIP.error }), h("button", { class: "btn", text: "Tentar de novo", onclick: retryClip }));
  if (q) return h("div", { class: "empty-list" }, icon("search"), h("h3", { text: `Nada encontrado para “${q}”` }), h("p", { text: CLIP.filter === "files" ? "A busca olha o nome dos arquivos." : "A busca olha textos, nomes de arquivos e o que está escrito nas imagens." }), h("button", { class: "btn", text: "Limpar busca", onclick: () => { $("q").value = ""; setQuery(""); $("q").focus(); } }));
  const t = {
    all: ["Nada por aqui ainda", "Copie algo neste aparelho ou envie um arquivo: tudo aparece nesta lista."],
    copied: ["Nada copiado ainda", CLIP.state?.state === "paused" ? "A área de transferência está pausada." : "O que você copiar aqui, ou em um aparelho ligado, aparece nesta lista."],
    files: ["Nenhum arquivo enviado ou recebido", "Arraste arquivos até um aparelho para enviar."],
  }[CLIP.filter];
  return h("div", { class: "empty-list" }, icon(CLIP.filter === "files" ? "file" : "copy"), h("h3", { text: t[0] }), h("p", { text: t[1] }));
}

function renderFilters() {
  keepFocus($("filters"), () => fill($("filters"), FILTERS.map(([k, label]) =>
    h("button", { class: "pill-btn", type: "button", "aria-pressed": String(CLIP.filter === k), text: label, onclick: () => setFilter(k) }))));
}
function setFilter(k) { CLIP.filter = k; CLIP.limit = PAGE; CLIP.shown = PAGE; CLIP.loading = true; renderFilters(); renderRecent(); fetchClip(); }
let qTimer = 0;
function setQuery(v) { CLIP.q = v; CLIP.limit = PAGE; CLIP.shown = PAGE; clearTimeout(qTimer); fetchClip(); renderRecent(); }
$("q").addEventListener("input", (e) => { clearTimeout(qTimer); const v = e.target.value; qTimer = setTimeout(() => setQuery(v), 180); });
$("q").addEventListener("keydown", (e) => { if (e.key === "Escape" && e.target.value) { e.stopPropagation(); e.target.value = ""; setQuery(""); } });
// Teclado na lista: seta para baixo sai da busca, setas andam, Enter copia e Delete apaga.
$("q").addEventListener("keydown", (e) => { if (e.key === "ArrowDown") { e.preventDefault(); clipRows()[0]?.focus(); } });
$("recent").addEventListener("keydown", (e) => {
  const row = e.target.closest(".item.clip");
  if (!row || S.menu) return;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const rows = clipRows(), i = rows.indexOf(row) + (e.key === "ArrowDown" ? 1 : -1);
    if (i < 0) $("q").focus(); else rows[i]?.focus();
  } else if (e.target !== row) return; // num botão da linha, a tecla é dele
  else if (e.key === "Enter") { e.preventDefault(); copyItem(row.dataset.id); }
  else if (e.key === "Delete") { e.preventDefault(); deleteItem(row.dataset.id); }
});
$("recent").addEventListener("click", (e) => {
  const row = e.target.closest(".item.clip");
  if (row && !e.target.closest("button") && !String(getSelection())) copyItem(row.dataset.id);
});
$("btn-pause").addEventListener("click", togglePause);

$("clear-recent").addEventListener("click", () => {
  const go = async () => {
    closeModal("clear");
    await call("clear_finished"); await call("clear_history");
    const n = clipOn() ? await call("clip_clear") : 0;
    S.snap.transfers = S.snap.transfers.filter((t) => !t.finished); S.snap.history = [];
    CLIP.shown = PAGE;
    renderRecent(); fetchClip();
    toast(n ? `Histórico limpo (${n} ${n === 1 ? "item copiado" : "itens copiados"}); fixados ficam` : "Histórico limpo");
  };
  openModal("clear",
    modal("Limpar o histórico?", h("p", { text: "Apaga os itens copiados e as transferências concluídas. Os itens fixados ficam, e os arquivos já recebidos continuam na pasta de recebimento." }),
      [h("button", { class: "btn", text: "Cancelar", onclick: () => closeModal("clear") }), h("button", { class: "btn danger", text: "Limpar", onclick: go })]),
    () => closeModal("clear"));
});

function renderRecent() {
  if (!S.snap) return;
  const st = CLIP.state?.state;
  const pb = $("btn-pause");
  pb.hidden = !CLIP.state || ["off", "error", "standby"].includes(st);
  pb.textContent = st === "paused" ? "Retomar" : "Pausar";
  pb.setAttribute("aria-pressed", String(st === "paused"));
  pb.title = st === "paused" ? "Voltar a copiar, enviar e receber" : "Pausar a área de transferência (nada sai nem entra)";
  renderNotices();
  const rows = buildRows();
  const shown = rows.slice(0, CLIP.shown);
  const more = rows.length > shown.length || (CLIP.items.length >= CLIP.limit && CLIP.limit < MAX_CLIP);
  const body = CLIP.loading && !rows.length
    ? h("div", { class: "empty-list", role: "status" }, h("div", { class: "skel" }), h("div", { class: "skel" }), h("div", { class: "skel short" }), h("p", { class: "hint", text: "Carregando…" }))
    : shown.length
      ? h("div", { class: "list" }, shown.map((r) => (r.k === "c" ? clipRow(r.it) : r.k === "t" ? recentRow(r.t) : historyRow(r.e))))
      : emptyBox();
  // Foco numa linha: volta ao mesmo item ou, se ele saiu, ao que ficou no lugar.
  const row = document.activeElement?.matches?.("#recent .item.clip") ? document.activeElement : null;
  const at = row ? clipRows().indexOf(row) : -1;
  keepFocus($("recent"), () => fill($("recent"), body,
    more ? h("div", { class: "list-foot" }, h("button", { class: "link", text: "Mostrar mais", onclick: () => { CLIP.shown += PAGE; if (CLIP.items.length >= CLIP.limit) { CLIP.limit = Math.min(MAX_CLIP, CLIP.limit + PAGE); fetchClip(); } renderRecent(); } })) : null));
  if (row) {
    const now = clipRows();
    (now.find((r) => r.dataset.id === row.dataset.id) || now[at] || now[now.length - 1] || $("q")).focus({ preventScroll: true });
  }
  const any = rows.length || S.snap.transfers.some((t) => t.finished) || S.snap.history.length;
  $("clear-recent").hidden = !any;
}
$("chip-ts").addEventListener("click", () => toast(TAILSCALE[S.snap.tailscale] || ""));
$("btn-empty-add").addEventListener("click", () => addDialog());

/* ---------- janelas (modais) ---------- */
function openModal(key, node, onOutside) {
  closeModal(key);
  S.modals.push({ key, node, onOutside });
  drawModals();
  node.querySelector("input:not(:disabled), button:not(:disabled)")?.focus();
}
function closeModal(key) {
  S.modals = S.modals.filter((m) => m.key !== key);
  drawModals();
}
function drawModals() {
  const host = $("modal-host");
  const top = S.modals[S.modals.length - 1];
  host.hidden = !top;
  host.replaceChildren(...(top ? [top.node] : []));
}
$("modal-host").addEventListener("mousedown", (e) => {
  if (e.target === e.currentTarget) S.modals[S.modals.length - 1]?.onOutside?.();
});

function modal(title, body, actions) {
  return h("div", { class: "modal", role: "dialog", "aria-modal": "true", "aria-label": title },
    h("h2", { text: title }), body, h("div", { class: "modal-actions" }, actions));
}

/** Confirmação de descarte (gaveta, Renomear, Adicionar, itens do Enviar para…): clique fora ou Esc continuam editando. */
function askDiscard(title, text, discard) {
  openModal("discard",
    modal(title, h("p", { text }),
      [h("button", { class: "btn primary", text: "Continuar editando", onclick: () => closeModal("discard") }), h("button", { class: "btn danger", text: "Descartar", onclick: () => { closeModal("discard"); discard(); } })]),
    () => closeModal("discard"));
}

function openPrompt(ev) {
  if (ev.type === "pair_prompt") {
    // Com a área fechada o pareamento não a liga: a chave não pode prometer isso.
    const can = clipOn();
    const clipSw = h("input", { type: "checkbox", checked: can, disabled: !can });
    const answer = (ok) => { closeModal("pair"); S.snap.pending = S.snap.pending.filter((e) => e.req_id !== ev.req_id); call("confirm_pair", { reqId: ev.req_id, ok, clip: clipSw.checked }); };
    const code = ev.code.replace(/(\d{3})(\d{3})/, "$1 $2");
    openModal("pair",
      modal(`Parear com ${ev.peer_name}`,
        h("div", {}, h("div", { class: "code", text: code }), h("p", { class: "hint", text: "Confirme que este mesmo código aparece no outro aparelho. Se for diferente, cancele." }),
          h("label", { class: "switch inline" }, clipSw, h("span", {}, h("span", { text: "Ligar a área de transferência" }), h("div", { class: "hint", text: can ? "Textos, imagens e arquivos copiados passam a ser trocados com este aparelho, nos dois lados. Dá para desligar depois no cartão dele." : "A área de transferência está desligada agora. Ligue depois no cartão do aparelho." })), h("span", { class: "tog", "aria-hidden": "true" }))),
        [h("button", { class: "btn", text: "Cancelar", onclick: () => answer(false) }), h("button", { class: "btn primary", text: "É o mesmo código", onclick: () => answer(true) })]),
      () => answer(false));
  } else if (ev.type === "offer") {
    const answer = (accept) => { closeModal("offer-" + ev.tid); call("respond_offer", { tid: ev.tid, accept }); };
    openModal("offer-" + ev.tid,
      modal(`${ev.peer_name} quer enviar`,
        h("p", { text: `${ev.summary} · ${ev.files} ${ev.files === 1 ? "arquivo" : "arquivos"} · ${fmtBytes(ev.total)}` }),
        [h("button", { class: "btn", text: "Recusar", onclick: () => answer(false) }), h("button", { class: "btn primary", text: "Aceitar", onclick: () => answer(true) })]),
      () => answer(false));
  }
}

function renameDialog(p) {
  closeMenu();
  const input = h("input", { class: "input", value: p.name, "aria-label": "Novo nome" });
  const save = async () => { const v = input.value.trim(); closeModal("rename"); if (v && v !== p.name) { await call("rename_peer", { id: p.id, name: v }); refreshPeers(); } };
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") save(); });
  const leave = () => closeModal("rename");
  const tryLeave = () => (input.value.trim() !== p.name ? askDiscard("Descartar alterações?", "O novo nome ainda não foi salvo.", leave) : leave());
  openModal("rename", modal("Renomear aparelho", input, [h("button", { class: "btn", text: "Cancelar", onclick: leave }), h("button", { class: "btn primary", text: "Salvar", onclick: save })]), tryLeave);
  input.select();
}

function revokeDialog(p) {
  closeMenu();
  const go = async () => { closeModal("revoke"); await call("unpair", { id: p.id }); toast(`${p.name} não está mais pareado`); refreshPeers(); };
  openModal("revoke",
    modal(`Revogar ${p.name}?`, h("p", { text: "Esse aparelho deixa de poder enviar para este. Para voltar, é preciso parear de novo." }),
      [h("button", { class: "btn", text: "Cancelar", onclick: () => closeModal("revoke") }), h("button", { class: "btn danger", text: "Revogar", onclick: go })]),
    () => closeModal("revoke"));
}

/** Cartão "Parear / adicionar por nome ou IP": o aparelho entra na grade e aparece com "Parear". */
function addDialog() {
  const input = h("input", { class: "input", placeholder: "Nome ou IP (ex.: casa-pc ou 100.64.0.5)", "aria-label": "Nome ou IP do aparelho", autocomplete: "off", spellcheck: "false" });
  const add = async () => {
    const text = input.value.trim();
    if (!text) return;
    const p = await call("add_remote", { text });
    if (p) { closeModal("add"); toast(`${p.name} encontrado`); refreshPeers(); }
  };
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") add(); });
  const leave = () => closeModal("add");
  const tryLeave = () => (input.value.trim() ? askDiscard("Descartar alterações?", "O nome ou IP digitado ainda não foi adicionado.", leave) : leave());
  openModal("add",
    modal("Adicionar por nome ou IP",
      h("div", {}, input, h("p", { class: "hint", text: "Aparelhos da rede local aparecem sozinhos na grade. Para os de fora, use o nome do Tailscale ou o IP 100.x." })),
      [h("button", { class: "btn", text: "Cancelar", onclick: leave }), h("button", { class: "btn primary", text: "Adicionar", onclick: add })]),
    tryLeave);
  input.focus();
}

/* ---------- painel "Enviar para…" ---------- */
const sendOpen = () => S.modals.some((m) => m.key === "send");
function cancelSend() { S.staged = []; S.targets.clear(); closeModal("send"); }
function openSendPanel() {
  if (!S.staged.length) return;
  if (sendOpen()) return renderSend();
  const node = h("div", { class: "modal", role: "dialog", "aria-modal": "true", "aria-label": "Enviar para…" });
  // Clique fora/Esc com itens pedem confirmação; o botão Cancelar descarta direto.
  openModal("send", node, () => (S.staged.length ? askDiscard("Descartar os itens?", "Os arquivos escolhidos não serão enviados.", cancelSend) : cancelSend()));
  renderSend();
  node.querySelector(".target:not(:disabled), .btn.primary:not(:disabled)")?.focus();
}
function renderSend() {
  const node = S.modals.find((m) => m.key === "send")?.node;
  if (!node) return;
  const peers = pairedPeers();
  for (const id of [...S.targets]) if (!peers.some((p) => p.id === id && p.online)) S.targets.delete(id);
  const n = S.targets.size;
  const add = async (folder) => { (await call("pick_paths", { folder }) || []).forEach(addStaged); renderSend(); };
  keepFocus(node, () => fill(node,
    h("h2", { text: "Enviar para…" }),
    h("div", { class: "chips" }, S.staged.map((p) =>
      h("div", { class: "chip", title: p },
        h("span", { text: base(p) }),
        h("button", { "aria-label": `Remover ${base(p)}`, text: "✕", onclick: () => { S.staged = S.staged.filter((x) => x !== p); S.staged.length ? renderSend() : cancelSend(); } })))),
    h("div", {}, h("button", { class: "link", text: "+ Arquivos", onclick: () => add(false) }), h("button", { class: "link", text: "+ Pasta", onclick: () => add(true) })),
    peers.length
      ? h("div", { class: "targets", role: "group", "aria-label": "Destinos" }, peers.map((p) =>
          h("button", { class: "target", role: "checkbox", "aria-checked": String(S.targets.has(p.id)), disabled: !p.online, onclick: () => { S.targets.has(p.id) ? S.targets.delete(p.id) : S.targets.add(p.id); renderSend(); } },
            h("span", { class: "tick" }, icon("check")),
            h("span", { class: "grow" }, p.name, h("div", { class: "sub", text: p.online ? ROUTES[p.route] || "Pronto" : "Fora da rede" })))))
      : h("p", { class: "hint", text: "Pareie um aparelho para poder enviar." }),
    h("div", { class: "modal-actions" },
      h("button", { class: "btn", text: "Cancelar", onclick: cancelSend }),
      h("button", {
        class: "btn primary", disabled: !n, text: n ? `Enviar para ${n} ${n === 1 ? "aparelho" : "aparelhos"}` : "Escolha um aparelho",
        onclick: async () => { if (await sendTo([...S.targets], S.staged)) { S.staged = []; S.targets.clear(); closeModal("send"); } },
      }))));
}

/* ---------- configurações ---------- */
const clipDirty = () => !!S.drawer?.clip && JSON.stringify(S.drawer.clip.draft) !== JSON.stringify(S.drawer.clip.orig);
const dirty = () => S.drawer && (JSON.stringify(S.drawer.draft) !== JSON.stringify(S.snap.settings) || clipDirty());

function openSettings() {
  if (S.drawer) return;
  S.drawer = { draft: { ...S.snap.settings }, saving: false, clip: null };
  drawDrawer();
  $("drawer").querySelector("input")?.focus();
  // Ajustes da área de transferência vêm do próprio motor; desligada, a seção só avisa.
  const d = S.drawer;
  invoke("clip_settings").then((c) => {
    if (S.drawer !== d) return;
    const draft = { ...c, ignored_apps: (c.ignored_apps || []).join(", ") };
    d.clip = { draft, orig: { ...draft } };
    drawDrawer();
  }).catch(() => {});
}
/** A pessoa pediu para instalar: só aí uma falha vira aviso na janela. */
let installAsked = false;
const upd = () => S.snap?.update || { state: "idle" };
const installing = () => upd().state === "installing";
/** Ponto na engrenagem quando há versão nova esperando. */
function markUpdate() {
  $("btn-settings").classList.toggle("has-update", upd().state === "available");
  if (!["installing", "error"].includes(upd().state)) installAsked = false;
  renderNotices();
}
async function checkNow() {
  if (["checking", "installing"].includes(upd().state)) return;
  S.snap.update = { state: "checking" };
  drawDrawer();
  S.snap.update = (await call("check_update")) || { state: "idle" };
  markUpdate();
  if (S.drawer) drawDrawer();
}
function installNow() {
  if (installing()) return;
  const go = async () => {
    closeModal("install");
    installAsked = true;
    S.snap.update = { state: "installing" };
    markUpdate();
    drawDrawer();
    // Sucesso: o app reinicia. Falha: o estado "error" chega pelo evento e aparece no bloco.
    try { await invoke("install_update"); } catch (e) { if (installing()) { S.snap.update = { state: "error", message: String(e) }; markUpdate(); drawDrawer(); } }
  };
  const busy = S.snap.transfers.some((t) => !t.finished);
  if (!busy) return go();
  openModal("install",
    modal("Há transferências em andamento", h("p", { text: "Instalar agora reinicia o RenanDrop e interrompe o que está sendo enviado ou recebido." }),
      [h("button", { class: "btn primary", text: "Esperar", onclick: () => closeModal("install") }), h("button", { class: "btn danger", text: "Instalar mesmo assim", onclick: go })]),
    () => closeModal("install"));
}
async function retryUpdate() {
  await checkNow();
  if (upd().state === "available") return installNow();
  installAsked = true;
  markUpdate();
}
function updateBlock() {
  const u = upd();
  const v = S.snap.version || {};
  const line = {
    idle: "Ainda não verificado.",
    checking: "Procurando…",
    up_to_date: "Você está na versão mais recente.",
    available: `Versão ${u.version} disponível.`,
    installing: "Baixando e conferindo a assinatura… o app reinicia sozinho.",
    error: u.message,
  }[u.state] || "";
  return h("div", { class: "field", id: "updates" }, h("span", { class: "label", text: "Atualizações" }),
    h("p", { class: "hint", text: `Versão atual: v${v.version || "0.0.0"}` }),
    h("p", { class: "upd-line" + (u.state === "error" ? " err" : ""), id: "upd-line", role: "status", text: line }),
    h("div", { class: "upd-actions" },
      h("button", { class: "btn", id: "upd-check", text: u.state === "checking" ? "Procurando…" : "Procurar agora", "aria-disabled": String(u.state === "checking" || installing()), onclick: checkNow }),
      u.state === "available" ? h("button", { class: "btn primary", id: "upd-install", text: "Instalar e reiniciar", onclick: installNow }) : null),
    h("p", { class: "hint", text: "Só instala o que estiver assinado pelo autor do RenanDrop." }));
}
/** Pastas liberadas valem na hora (como as atualizações), fora do rascunho do Salvar. */
async function changeShared(cmd, args) {
  const dirs = await call(cmd, args);
  if (!dirs) return;
  S.snap.settings.shared_dirs = dirs;
  if (S.drawer) { S.drawer.draft.shared_dirs = dirs; drawDrawer(); }
}
async function shareFolder() {
  const path = await call("pick_recv_dir");
  if (path) changeShared("share_dir", { path });
}
/** No Windows o caminho canônico vem como `\\?\C:\...`; mostra sem o prefixo. */
const shownPath = (p) => p.replace(/^\\\\\?\\(?=[A-Za-z]:)/, "");
function sharedBlock() {
  const dirs = S.snap.settings.shared_dirs || [];
  const who = S.snap.peers.filter((p) => p.can_browse).map((p) => p.name);
  return h("div", { class: "field", id: "shared" }, h("span", { class: "label", text: "Pastas liberadas" }),
    h("p", { class: "hint", text: "Aparelhos com permissão veem e baixam arquivos destas pastas, só leitura. Nada é liberado por padrão." }),
    dirs.length
      ? h("ul", { class: "shared-list" }, dirs.map((d) => h("li", {},
          h("div", { class: "shared-info" }, h("span", { class: "shared-name", text: d.name }), h("span", { class: "hint shared-path", text: shownPath(d.path), title: shownPath(d.path) })),
          h("button", { class: "btn", text: "Revogar", "aria-label": `Revogar ${d.name}`, onclick: () => changeShared("unshare_dir", { id: d.id }) }))))
      : h("p", { class: "hint", text: "Nenhuma pasta liberada." }),
    h("div", { class: "upd-actions" }, h("button", { class: "btn", id: "share-add", text: "Liberar pasta…", onclick: shareFolder })),
    h("p", { class: "hint", text: who.length ? `Com permissão: ${who.join(", ")}.` : "Nenhum aparelho tem permissão. Ligue em ⋯ > “Pode navegar nas pastas liberadas”." }));
}
function requestCloseSettings() {
  if (!S.drawer || S.drawer.saving || installing()) return;
  if (!dirty()) return closeSettings();
  askDiscard("Descartar alterações?", "As mudanças nas configurações ainda não foram salvas.", closeSettings);
}
function closeSettings() {
  S.drawer = null;
  applyTheme(S.snap.settings.theme);
  $("drawer").hidden = true;
  $("overlay").hidden = true;
}
async function saveSettings() {
  const d = S.drawer;
  d.saving = true;
  drawDrawer();
  if (clipDirty()) {
    const { draft, orig } = d.clip;
    const patch = {};
    for (const k of Object.keys(draft)) if (draft[k] !== orig[k]) patch[k] = k === "ignored_apps" ? draft[k].split(",").map((a) => a.trim()).filter(Boolean) : draft[k];
    const c = await call("clip_set_settings", { patch });
    if (!c) { d.saving = false; drawDrawer(); return; }
    d.clip = { draft: { ...c, ignored_apps: (c.ignored_apps || []).join(", ") }, orig: { ...c, ignored_apps: (c.ignored_apps || []).join(", ") } };
    fetchClipState();
  }
  const saved = await call("update_settings", { patch: d.draft });
  if (saved) {
    S.snap.settings = saved;
    $("me").textContent = `${saved.device_name} · ${S.snap.port}`;
    toast("Configurações salvas");
    closeSettings();
  } else {
    d.saving = false;
    drawDrawer();
  }
}

/** Combinação apertada no campo do atalho vira texto ("Ctrl+Alt+V"). Letras soltas seguem digitáveis. */
function captureHotkey(e, set) {
  const put = (v) => { e.preventDefault(); e.target.value = v; set(v); };
  const plain = !e.ctrlKey && !e.altKey && !e.metaKey;
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); e.target.blur(); return; }
  if (plain && !e.shiftKey && (e.key === "Backspace" || e.key === "Delete")) return put("");
  if (plain || e.key === "Tab" || !e.code || e.getModifierState("AltGraph")) return;
  if (["Control", "Shift", "Alt", "Meta", "OS", "Super"].includes(e.key)) return;
  const onlyCtrl = e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey;
  if (onlyCtrl && /^[acvxz]$/i.test(e.key)) return; // edição normal do campo
  const keys = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super", e.code.replace(/^(Key|Digit)/, "")];
  put(keys.filter(Boolean).join("+"));
}
const OCR_MISSING = "Sem o Tesseract neste PC, nenhuma imagem é lida. Para instalar: no Linux, sudo apt install tesseract-ocr tesseract-ocr-por; no Windows, o instalador do UB Mannheim, com o idioma português.";

function clipBlock(d) {
  const c = d.clip;
  const head = h("span", { class: "label", text: "Área de transferência" });
  if (!c) return h("div", { class: "field", id: "clip-settings" }, head,
    h("p", { class: "hint", text: clipOn() || !CLIP.state ? "Carregando…" : "Indisponível enquanto a área de transferência está desligada ou em espera." }));
  const set = (k, v) => { c.draft[k] = v; $("save-btn").disabled = !dirty(); };
  const sw = (k, label, hint) => h("label", { class: "switch" },
    h("input", { type: "checkbox", checked: !!c.draft[k], disabled: d.saving, onchange: (e) => { set(k, e.target.checked); } }),
    h("span", {}, h("span", { text: label }), hint ? h("div", { class: "hint", text: hint }) : null),
    h("span", { class: "tog", "aria-hidden": "true" }));
  const num = (k, id, label, unit) => h("div", { class: "num-row" }, h("label", { for: id, text: label }),
    h("div", { class: "num-box" }, h("input", { class: "input", id, type: "number", min: "1", value: String(c.draft[k]), disabled: d.saving, oninput: (e) => set(k, Math.max(1, Math.round(+e.target.value) || 1)) }), h("span", { class: "hint", text: unit })));
  return h("div", { class: "field", id: "clip-settings" }, head,
    sw("sync_images", "Compartilhar imagens", "Imagens copiadas vão para os aparelhos ligados."),
    sw("sync_files", "Compartilhar arquivos", "Arquivos copiados vão para os aparelhos ligados."),
    sw("ocr_images", "Ler o texto das imagens", "Leitura local, sem rede: a busca passa a achar prints."),
    CLIP.state?.ocr?.enabled && !CLIP.state.ocr.available ? h("p", { class: "hint warn-hint", text: OCR_MISSING }) : null,
    sw("auto_paste", "Colar direto ao escolher na lista rápida"),
    h("label", { for: "f-hotkey", text: "Atalho da lista rápida" }),
    h("input", { class: "input", id: "f-hotkey", value: c.draft.hotkey, disabled: d.saving, placeholder: "Sem atalho", autocomplete: "off", spellcheck: "false", "aria-describedby": "hk-hint", onkeydown: (e) => captureHotkey(e, (v) => set("hotkey", v)), oninput: (e) => set("hotkey", e.target.value) }),
    h("p", { class: "hint", id: "hk-hint", text: "Clique e aperte as teclas. Backspace limpa; vazio = sem atalho." }),
    num("retention_days", "f-ret", "Guardar o histórico por", "dias"),
    num("max_blob_mb", "f-blob", "Maior item compartilhado", "MB"),
    num("store_cap_mb", "f-cap", "Espaço de imagens e arquivos", "MB"),
    h("label", { for: "f-ign", text: "Apps ignorados (separe por vírgula)" }),
    h("input", { class: "input", id: "f-ign", value: c.draft.ignored_apps, disabled: d.saving, autocomplete: "off", spellcheck: "false", oninput: (e) => set("ignored_apps", e.target.value) }),
    h("p", { class: "hint", text: "Cópias desses apps (gerenciadores de senha, por exemplo) nunca entram na lista." }));
}

function drawDrawer() {
  const d = S.drawer;
  const dr = $("drawer");
  $("overlay").hidden = dr.hidden = !d;
  if (!d) return;
  const typing = (k) => (e) => { d.draft[k] = k === "lanes" ? +e.target.value : e.target.value; $("save-btn").disabled = !dirty(); };
  const set = (k, v) => { d.draft[k] = v; if (k === "theme") applyTheme(v); drawDrawer(); };
  const sw = (k, label, hint) => h("label", { class: "switch" },
    h("input", { type: "checkbox", checked: !!d.draft[k], disabled: d.saving, onchange: (e) => set(k, e.target.checked) }),
    h("span", {}, h("span", { text: label }), hint ? h("div", { class: "hint", text: hint }) : null),
    h("span", { class: "tog", "aria-hidden": "true" }));
  const items = () => [...dr.querySelectorAll("input, button")];
  const focusIdx = dr.contains(document.activeElement) ? items().indexOf(document.activeElement) : -1;
  const caret = focusIdx >= 0 && document.activeElement.type === "text" ? [document.activeElement.selectionStart, document.activeElement.selectionEnd] : null;
  const scroll = dr.querySelector(".drawer-body")?.scrollTop || 0; // redesenhar não pode devolver a gaveta ao topo
  dr.replaceChildren(
    h("div", { class: "drawer-head" }, h("h2", { id: "drawer-title", text: "Configurações" }),
      h("button", { class: "icon-btn", "aria-label": "Fechar", title: "Fechar", text: "✕", disabled: installing(), onclick: requestCloseSettings })),
    h("div", { class: "drawer-body" },
      h("div", { class: "field" }, h("label", { for: "f-name", text: "Nome deste aparelho" }),
        h("input", { class: "input", id: "f-name", value: d.draft.device_name, disabled: d.saving, oninput: typing("device_name") })),
      h("div", { class: "field" }, h("label", { for: "f-dir", text: "Pasta de recebimento" }),
        h("div", { class: "path-row" },
          h("input", { class: "input", id: "f-dir", value: d.draft.recv_dir, disabled: d.saving, oninput: typing("recv_dir") }),
          h("button", { class: "btn", text: "Escolher", disabled: d.saving, onclick: async () => { const p = await call("pick_recv_dir"); if (p) set("recv_dir", p); } }))),
      h("div", { class: "field" }, h("span", { class: "label", text: "Tema" }),
        h("div", { class: "seg", role: "group", "aria-label": "Tema" }, [["auto", "Automático"], ["light", "Claro"], ["dark", "Escuro"]].map(([v, l]) =>
          h("button", { "aria-pressed": String(d.draft.theme === v), text: l, onclick: () => set("theme", v) })))),
      sw("auto_accept", "Aceitar envios de aparelhos pareados sem perguntar", "Cada aparelho ainda pode ter sua própria regra."),
      sw("notifications", "Mostrar notificações"),
      sw("autostart", "Iniciar com o sistema", "Fica na bandeja, pronto para receber."),
      sw("tailscale", "Procurar aparelhos pelo Tailscale", "Só usado se o Tailscale estiver instalado e conectado."),
      sw("auto_update", "Procurar atualizações automaticamente", "Ao iniciar e a cada 6 horas; você decide quando instalar."),
      h("div", { class: "field" }, h("label", { id: "lanes-label", for: "f-lanes", text: `Conexões paralelas por envio: ${d.draft.lanes}` }),
        h("input", { id: "f-lanes", type: "range", min: "1", max: "8", value: String(d.draft.lanes), disabled: d.saving, oninput: (e) => { typing("lanes")(e); $("lanes-label").textContent = `Conexões paralelas por envio: ${d.draft.lanes}`; } }),
        h("p", { class: "hint", text: "Mais conexões aproveitam melhor a rede; 4 serve para a maioria." })),
      sharedBlock(),
      clipBlock(d),
      legacyUndoBlock(),
      updateBlock(),
      h("div", { class: "field" }, h("span", { class: "label", text: "Sair" }),
        h("button", { class: "btn danger", text: "Encerrar o RenanDrop", onclick: () => call("quit") }),
        h("p", { class: "hint", text: "Fechar a janela só a esconde; o app continua recebendo pela bandeja." }))),
    h("div", { class: "drawer-foot" },
      h("button", { class: "btn", text: "Cancelar", disabled: d.saving || installing(), onclick: requestCloseSettings }),
      h("button", { class: "btn primary", id: "save-btn", text: d.saving ? "Salvando…" : "Salvar", disabled: d.saving || installing() || !dirty(), onclick: saveSettings })));
  dr.querySelector(".drawer-body").scrollTop = scroll;
  if (focusIdx >= 0) items()[focusIdx]?.focus({ preventScroll: true });
  if (caret) try { document.activeElement.setSelectionRange(...caret); } catch {}
}
$("overlay").addEventListener("mousedown", requestCloseSettings);

/* ---------- ligações fixas ---------- */
$("btn-settings").addEventListener("click", openSettings);
$("btn-send").addEventListener("click", openSendMenu);
// Com o menu aberto, o clique fora só fecha o menu: não chega ao cartão por baixo.
document.addEventListener("click", (e) => {
  if (!S.menu || e.target.closest?.(".menu, .more, #btn-send")) return;
  e.preventDefault(); e.stopPropagation(); closeMenu();
}, true);
/** Mantém o Tab dentro da janela ou da gaveta aberta. */
function trapTab(e, box) {
  const f = [...box.querySelectorAll("button, input, select, [tabindex='0']")].filter((el) => !el.disabled && el.offsetParent !== null);
  if (!f.length) return;
  const i = f.indexOf(document.activeElement);
  if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1].focus(); }
  else if (!e.shiftKey && (i === f.length - 1 || i < 0)) { e.preventDefault(); f[0].focus(); }
}
document.addEventListener("keydown", (e) => {
  if (S.menu && !S.modals.length) {
    const btns = [...$("menu-host").querySelectorAll("button:not(:disabled)")];
    const i = btns.indexOf(document.activeElement);
    if (e.key === "ArrowDown") { e.preventDefault(); btns[(i + 1) % btns.length]?.focus(); return; }
    if (e.key === "ArrowUp") { e.preventDefault(); btns[(i - 1 + btns.length) % btns.length]?.focus(); return; }
    if (e.key === "Tab") { closeMenu(); return; }
  }
  if (e.key === "Tab") {
    if (S.modals.length) trapTab(e, $("modal-host"));
    else if (S.drawer) trapTab(e, $("drawer"));
    return;
  }
  if (e.key !== "Escape") return;
  if (S.modals.length) S.modals[S.modals.length - 1].onOutside?.();
  else if (S.menu) closeMenu(true);
  else if (S.drawer) requestCloseSettings();
});
document.addEventListener("contextmenu", (e) => { if (!e.defaultPrevented) e.preventDefault(); });
setInterval(() => { if (S.snap && !S.menu && !S.drawer && !S.modals.length) refreshPeers(); }, 10000);

load();
