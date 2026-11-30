"use strict";
// Gaveta da borda da tela. O Rust cria esta janela escondida quando o app abre, mostra-a quando um
// arraste começa e repassa os eventos de arrastar dela ("edge"); o envio usa o mesmo comando `send`
// da janela principal. Como a página não recarrega, o estado volta ao zero ao esconder.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const S = {
  peers: [],
  open: false,
  dragging: true,
  paths: [],
  hover: null,
  jobs: new Map(), // id do envio -> { peer, t: evento de transferência | null }
  sending: 0, // chamadas de `send` ainda sem resposta (a varredura de uma pasta grande demora)
  early: new Map(), // eventos de transferência chegados antes da resposta de `send`
  leaveTimer: 0,
  closeTimer: 0,
};

const ICON_PHONE = '<svg viewBox="0 0 24 24"><rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/></svg>';
const ICON_PC = '<svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></svg>';
const isPhone = (n) => /celular|phone|android|pixel|galaxy|moto|xiaomi|redmi|tablet|ipad/i.test(n);

/* ---------- estado do arraste ---------- */
function setOpen(open) {
  if (S.open === open) return;
  S.open = open;
  document.body.classList.toggle("open", open);
  $("panel").hidden = !open;
  invoke("edge_layout", { open });
  if (open) draw();
}

const busy = () => S.sending > 0 || [...S.jobs.values()].some((j) => !j.t || !j.t.finished);

/** Com todos os envios encerrados, fecha depois de dar tempo de ler o resultado. */
function settle() {
  if (busy()) return;
  const ok = [...S.jobs.values()].every((x) => x.t && x.t.state === "done");
  maybeClose(ok ? 2500 : 5000);
}

/** Esconde a janela e zera o estado para o próximo arraste. */
function close() {
  clearTimeout(S.closeTimer);
  clearTimeout(S.leaveTimer);
  S.jobs.clear();
  S.paths = [];
  S.hover = null;
  S.open = false;
  document.body.classList.remove("open");
  $("panel").hidden = true;
  invoke("edge_close");
}

/** Esconde a janela quando não há arraste nem envio para mostrar. */
function maybeClose(delay = 500) {
  clearTimeout(S.closeTimer);
  S.closeTimer = setTimeout(() => {
    if (!S.dragging && !busy()) close();
  }, delay);
}

function targetAt(x, y) {
  const r = window.devicePixelRatio || 1;
  const el = document.elementFromPoint(x / r, y / r);
  return el ? el.closest(".target") : null;
}

/** Aparelho do cartão sob o ponteiro, se ele aceitar envio. */
const targetId = (el) => (el && !el.classList.contains("off") ? el.dataset.id : null);

function setHover(el) {
  const id = targetId(el);
  if (id === S.hover) return;
  S.hover = id;
  draw();
}

async function drop(paths, x, y) {
  const id = targetId(targetAt(x, y));
  setHover(null);
  const peer = S.peers.find((p) => p.id === id);
  if (!peer || !paths.length) {
    if (!busy()) setOpen(false);
    return;
  }
  S.sending++;
  try {
    const ids = await invoke("send", { peerIds: [peer.id], paths });
    for (const id of ids) S.jobs.set(id, { peer, t: S.early.get(id) || null });
  } catch (e) {
    S.jobs.set(`erro-${Date.now()}`, { peer, t: { finished: true, state: "failed", error: String(e) } });
  } finally {
    S.sending--;
    if (!S.sending) S.early.clear();
  }
  draw();
  settle();
}

/* ---------- desenho ---------- */
function jobFor(peerId) {
  let last = null;
  for (const j of S.jobs.values()) if (j.peer.id === peerId) last = j;
  return last;
}

function sub(p) {
  const j = jobFor(p.id);
  if (S.hover === p.id) return "Soltar para enviar";
  if (j) {
    const t = j.t;
    if (!t) return "Preparando…";
    if (t.state === "waiting") return `Confirme no ${p.name}`;
    if (t.state === "done") return "Entregue ✓";
    if (t.state === "declined") return "Recusado no aparelho";
    if (t.state === "failed" || t.state === "cancelled") return t.error || "Não foi enviado";
    if (t.total) return `${Math.floor((t.bytes / t.total) * 100)}% · ${fmtBytes(t.speed || 0)}/s`;
    return "Conectando…";
  }
  return p.online ? (p.route === "tailnet" ? "Pelo Tailscale" : "Na rede local") : "Fora do ar";
}

function avatar(name) {
  const el = h("div", { class: "avatar" });
  el.innerHTML = isPhone(name) ? ICON_PHONE : ICON_PC; // ícones fixos deste arquivo
  return el;
}

function card(p) {
  const j = jobFor(p.id);
  const t = j && j.t;
  const cls = ["target"];
  if (!p.online) cls.push("off");
  if (S.hover === p.id) cls.push("hover");
  if (t && t.finished) cls.push(t.state === "done" ? "ok" : "bad");
  else if (j) cls.push("busy");
  const pct = t && t.total ? Math.min(100, (t.bytes / t.total) * 100) : t && t.state === "done" ? 100 : 0;
  return h("li", { class: cls.join(" "), "data-id": p.id },
    avatar(p.name),
    h("div", {}, h("div", { class: "name", text: p.name }), h("div", { class: "sub", text: sub(p) })),
    j && !(t && t.finished && t.state !== "done") ? h("div", { class: "bar" }, h("i", { style: `width:${pct}%` })) : null);
}

function draw() {
  if (!S.open) return;
  const paired = S.peers.filter((p) => p.paired).sort((a, b) => b.online - a.online || a.name.localeCompare(b.name));
  const list = paired.length
    ? paired.map(card)
    : [h("li", { class: "empty", text: "Nenhum aparelho pareado. Abra o RenanDrop para parear." })];
  $("targets").replaceChildren(...list);
  const n = S.paths.length;
  $("what").textContent = n === 1 ? base(S.paths[0]) : n > 1 ? `${n} itens` : "Solte em cima de um aparelho";
  $("foot").textContent = busy() ? "Pode fechar: o envio continua na bandeja." : "";
}

/* ---------- eventos ---------- */
const listening = [listen("edge", ({ payload: e }) => {
  switch (e.type) {
    case "enter":
      clearTimeout(S.leaveTimer);
      clearTimeout(S.closeTimer);
      if (e.paths && e.paths.length) S.paths = e.paths;
      setOpen(true);
      setHover(targetAt(e.x, e.y));
      break;
    case "over":
      setHover(targetAt(e.x, e.y));
      break;
    case "leave":
      setHover(null);
      // A troca de tamanho da janela pode gerar um "leave" falso logo antes de um "enter".
      clearTimeout(S.leaveTimer);
      S.leaveTimer = setTimeout(() => { if (!busy()) setOpen(false); }, 400);
      break;
    case "drop":
      clearTimeout(S.leaveTimer);
      drop(e.paths || S.paths, e.x, e.y);
      break;
    case "drag":
      S.dragging = e.active;
      if (!e.active) maybeClose();
      else {
        clearTimeout(S.closeTimer);
        refresh(); // aparelhos e tema podem ter mudado desde o último arraste
      }
      break;
  }
}),

listen("rd", ({ payload: ev }) => {
  if (ev.type === "peers") return refresh();
  if (ev.type !== "transfer") return;
  const j = S.jobs.get(ev.id);
  if (!j) {
    // O motor avisa antes de `send` responder; um envio rápido pode até terminar nesse meio-tempo.
    if (S.sending) S.early.set(ev.id, ev);
    return;
  }
  j.t = ev;
  draw();
  if (ev.finished) settle();
})];

$("close").addEventListener("click", close);

async function refresh() {
  const snap = await invoke("snapshot");
  S.peers = snap.peers;
  applyTheme(snap.settings.theme);
  showVersion(snap.version);
  draw();
}

(async () => {
  // Só lê o estado depois de os avisos estarem chegando, para nenhum cair no meio.
  await Promise.all(listening);
  await refresh();
  // O arraste pode ter começado (ou até entrado na gaveta) antes de esta página carregar
  // (logo depois de abrir o app).
  const st = await invoke("edge_state");
  S.dragging = st.dragging;
  if (st.open) {
    if (st.paths.length) S.paths = st.paths;
    setOpen(true);
  }
  if (!S.dragging) maybeClose();
})();
