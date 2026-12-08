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
const HISTORY_SHOWN = 30; // acima disso o histórico mostra "Mostrar tudo (N)"

const S = {
  snap: null,
  staged: [], // itens do painel "Enviar para…"
  targets: new Set(),
  menu: null, // { id, x, y, alignRight } do aparelho; ou { kind: "send", x, y, alignRight }
  dropId: null, // cartão sob o arraste (sobrevive ao redesenho da grade)
  showAll: false, // histórico completo em Recentes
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
    case "update": S.snap.update = ev.update; markUpdate(); if (S.drawer) drawDrawer(); break;
    case "pair_prompt": case "offer": openPrompt(ev); break;
    case "pair_done":
      closeModal("pair");
      toast(ev.ok ? `Pareado com ${ev.peer_name}` : `Pareamento não concluído${ev.error ? `: ${ev.error}` : ""}`, !ev.ok);
      refreshPeers();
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
    !p.paired ? h("button", { class: "btn small primary go-btn", text: "Parear", disabled: !p.online, onclick: (e) => { e.stopPropagation(); call("pair", { peerId: p.id }); } }) : null,
    h("button", {
      class: "icon-btn more", "aria-label": `Mais opções de ${p.name}`, "aria-haspopup": "menu", "aria-expanded": String(open),
      onclick: (e) => { e.stopPropagation(); if (S.menu?.id === p.id) closeMenu(); else { const r = e.currentTarget.getBoundingClientRect(); openMenu(p, r.right, r.bottom + 4, true); } },
    }, icon("more")));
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

/* ---------- Recentes ---------- */
$("clear-recent").addEventListener("click", () => {
  const go = async () => {
    closeModal("clear");
    await call("clear_finished"); await call("clear_history");
    S.snap.transfers = S.snap.transfers.filter((t) => !t.finished); S.snap.history = []; S.showAll = false; renderRecent();
  };
  openModal("clear",
    modal("Limpar o histórico e as transferências concluídas?", h("p", { text: "Os arquivos já recebidos continuam na pasta de recebimento; só a lista some." }),
      [h("button", { class: "btn", text: "Cancelar", onclick: () => closeModal("clear") }), h("button", { class: "btn danger", text: "Limpar", onclick: go })]),
    () => closeModal("clear"));
});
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
    icon(t.dir === "send" ? "up" : "down"),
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
    icon(e.dir === "send" ? "up" : "down"),
    h("div", { class: "grow" },
      h("div", { class: "title", text: e.summary, title: e.summary }),
      h("div", { class: "sub", text: `${e.dir === "send" ? "Para" : "De"} ${e.peer} · ${e.status === "done" ? "" : (STATES[e.status] || e.status) + " · "}${fmtBytes(e.bytes)} · ${fmtShort(e.ts)}` })),
    e.dir === "recv" && e.status === "done" && e.path ? h("div", { class: "acts" }, openBtns(e.path)) : null);
}

function renderRecent() {
  // Em andamento primeiro; envios que falharam nesta sessão ficam à mão para "Tentar de novo".
  const live = [...S.snap.transfers].filter((t) => !t.finished || (t.dir === "send" && t.state !== "done" && !t.id.startsWith("p")))
    .sort((a, b) => Number(a.finished) - Number(b.finished) || b.started - a.started);
  const twin = (e) => live.some((t) => t.finished && t.dir === e.dir && t.peer_name === e.peer && t.summary === e.summary && t.state === e.status);
  const all = S.snap.history.filter((e) => !twin(e));
  const hist = S.showAll ? all : all.slice(0, HISTORY_SHOWN);
  const any = S.snap.transfers.some((t) => t.finished) || S.snap.history.length;
  keepFocus($("recent"), () => fill($("recent"),
    live.length || hist.length
      ? h("div", { class: "list" }, live.map(recentRow), hist.map(historyRow))
      : null,
    all.length > hist.length ? h("div", { class: "list-foot" }, h("button", { class: "link", text: `Mostrar tudo (${all.length})`, onclick: () => { S.showAll = true; renderRecent(); } })) : null));
  $("clear-recent").hidden = !any;
  $("recent-box").hidden = !(live.length || hist.length);
}
$("chip-ts").addEventListener("click", () => toast(TAILSCALE[S.snap.tailscale] || ""));
$("btn-empty-add").addEventListener("click", () => addDialog());

/* ---------- janelas (modais) ---------- */
function openModal(key, node, onOutside) {
  closeModal(key);
  S.modals.push({ key, node, onOutside });
  drawModals();
  node.querySelector("input, button:not(:disabled)")?.focus();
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
    const answer = (ok) => { closeModal("pair"); S.snap.pending = S.snap.pending.filter((e) => e.req_id !== ev.req_id); call("confirm_pair", { reqId: ev.req_id, ok }); };
    const code = ev.code.replace(/(\d{3})(\d{3})/, "$1 $2");
    openModal("pair",
      modal(`Parear com ${ev.peer_name}`,
        h("div", {}, h("div", { class: "code", text: code }), h("p", { class: "hint", text: "Confirme que este mesmo código aparece no outro aparelho. Se for diferente, cancele." })),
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
const dirty = () => S.drawer && JSON.stringify(S.drawer.draft) !== JSON.stringify(S.snap.settings);

function openSettings() {
  if (S.drawer) return;
  S.drawer = { draft: { ...S.snap.settings }, saving: false };
  drawDrawer();
  $("drawer").querySelector("input")?.focus();
}
const upd = () => S.snap?.update || { state: "idle" };
const installing = () => upd().state === "installing";
/** Ponto na engrenagem quando há versão nova esperando. */
function markUpdate() {
  $("btn-settings").classList.toggle("has-update", upd().state === "available");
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
    S.snap.update = { state: "installing" };
    drawDrawer();
    // Sucesso: o app reinicia. Falha: o estado "error" chega pelo evento e aparece no bloco.
    try { await invoke("install_update"); } catch (e) { if (installing()) { S.snap.update = { state: "error", message: String(e) }; drawDrawer(); } }
  };
  const busy = S.snap.transfers.some((t) => !t.finished);
  if (!busy) return go();
  openModal("install",
    modal("Há transferências em andamento", h("p", { text: "Instalar agora reinicia o RenanDrop e interrompe o que está sendo enviado ou recebido." }),
      [h("button", { class: "btn primary", text: "Esperar", onclick: () => closeModal("install") }), h("button", { class: "btn danger", text: "Instalar mesmo assim", onclick: go })]),
    () => closeModal("install"));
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
