"use strict";
// Tauri falso: devolve um snapshot fixo e guarda os ouvintes de "rd" para a cena disparar eventos.
const q = new URLSearchParams(location.search);
const now = Date.now();
const snap = {
  id: "me", port: 47821, tailscale: q.get("ts") || "ok", pending: [],
  version: { version: "0.0.9", built: "2026-12-08T11:30:00Z" },
  update: { state: { 1: "available", 2: "installing" }[q.get("upd")] || "idle", version: "0.0.10" },
  settings: {
    device_name: "Notebook do Renan", port: 0, recv_dir: "/home/renan/Downloads/RenanDrop", auto_accept: false,
    lanes: 4, autostart: true, notifications: true, theme: q.get("theme") || "auto", tailscale: true,
    auto_update: true, remotes: [], shared_dirs: [{ id: "d1", name: "Documentos", path: "/home/renan/Documentos" }],
  },
  peers: q.get("scene") === "empty" ? [] : [
    { id: "p1", name: "PC Casa", online: true, paired: true, auto_accept: null, can_browse: false, addr: "192.168.0.12", route: "lan", manual: false },
    { id: "p2", name: "Escritório", online: true, paired: true, auto_accept: true, can_browse: true, addr: "100.64.0.5", route: "tailnet", manual: true },
    { id: "p3", name: "Notebook Ana", online: false, paired: true, auto_accept: false, can_browse: false, addr: null, route: null, manual: false },
    { id: "p4", name: "Sala de reunião", online: true, paired: false, auto_accept: null, can_browse: false, addr: "192.168.0.40", route: "lan", manual: false },
  ],
  transfers: q.get("scene") === "empty" ? [] : [
    { id: "t1", dir: "recv", peer_id: "p1", peer_name: "PC Casa", state: "receiving", summary: "IMG_2041.jpg e mais 3", files: 4, bytes: 41e6, total: 66e6, speed: 38e6, error: null, path: null, started: now, finished: false, route: "lan" },
  ],
  history: q.get("scene") === "empty" ? [] : [
    { ts: now - 3e5, dir: "send", peer: "PC Casa", summary: "Relatório-novembro.pdf", files: 1, bytes: 2.4e6, status: "done", path: null },
    { ts: now - 9e7, dir: "recv", peer: "Escritório", summary: "Fotos (pasta)", files: 48, bytes: 312e6, status: "done", path: "/home/renan/Downloads/RenanDrop/Fotos" },
    { ts: now - 2e8, dir: "send", peer: "Notebook Ana", summary: "contrato.docx", files: 1, bytes: 90e3, status: "failed", path: null },
  ],
};

// ---- área de transferência (dados fictícios) ----
// ?cs=active|paused|standby|error|off  ?items=0 (vazia)  ?fail=1 (lista falha)  ?slow=1 (carregando para sempre)
const cs = q.get("cs") || "active";
const min = 6e4;
let clipItems = q.get("items") === "0" ? [] : [
  { id: "c1", kind: "text", name: "", mime: "text/plain", size: 96, text: "Reunião com a Ana sexta às 14h30, sala 2. Levar a proposta revisada e o contrato assinado.", ts: now - 2 * min, pinned: true, origin: "me", ocr: null },
  { id: "c2", kind: "image", name: "Captura de tela", mime: "image/png", size: 412e3, text: null, ts: now - 5 * min, pinned: false, origin: "p1", ocr: "Boleto vencimento 15/12 valor R$ 1.280,00 pagar até sexta" },
  { id: "c3", kind: "text", name: "", mime: "text/plain", size: 41, text: "https://exemplo.com.br/relatorio?id=48213&ref=painel", ts: now - 14 * min, pinned: false, origin: "p2", ocr: null },
  { id: "c4", kind: "file", name: "proposta-final.pdf", mime: "application/pdf", size: 2.4e6, text: null, ts: now - 40 * min, pinned: false, origin: "me", ocr: null },
  { id: "c5", kind: "text", name: "", mime: "text/plain", size: 380, text: "Olá! Segue a cotação para o traslado executivo de segunda: sedan premium, motorista bilíngue, tarifa confirmada. Qualquer ajuste é só avisar por aqui.", ts: now - 3 * 36e5, pinned: false, origin: "me", ocr: null },
  { id: "c6", kind: "image", name: "Planta do salão", mime: "image/png", size: 1.1e6, text: null, ts: now - 26 * 36e5, pinned: false, origin: "me", ocr: "" },
  { id: "c7", kind: "text", name: "", mime: "text/plain", size: 20, text: "<img src=x onerror=alert(1)>", ts: now - 30 * 36e5, pinned: false, origin: "me", ocr: null },
  ...Array.from({ length: 70 }, (_, i) => ({ id: "f" + i, kind: "text", name: "", mime: "text/plain", size: 20, text: "Anotação rápida número " + (i + 1), ts: now - (40 + i) * 36e5, pinned: false, origin: "me", ocr: null })),
];
const mfold = (v) => String(v || "").normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
let paused = cs === "paused";
let devOn = { p1: true, p2: true, p3: false };
const clipSettings = { retention_days: 7, paused: false, ignored_apps: ["keepass", "bitwarden"], sync_images: true, sync_files: true, max_blob_mb: 50, store_cap_mb: 500, hotkey: "Ctrl+Alt+V", auto_paste: true, ocr_images: true };
// ?legacy=found|running|busy|done|error (RenanClip antigo)
let lg = q.get("legacy");
const lgBusy = () => lg === "busy";
const legacy = () => lg && ({
  found: true, running: lg === "running", imported: lg === "done", step: lgBusy() ? "importando" : null,
  result: lg === "done" ? { achados: 214, trazidos: 208, existentes: 6, fixados: 12, lapides: 31, ajustes: true } : null,
  error: lg === "error" ? "Nada foi alterado: o histórico do RenanClip está danificado. O RenanClip foi reaberto." : null,
  warning: null, can_undo: lg === "done",
});
const clipState = () => ({
  legacy: legacy() || null,
  state: lg === "running" || lgBusy() ? "standby" : cs === "active" || cs === "paused" ? (paused ? "paused" : "active") : cs,
  error: cs === "error" ? "O banco da área de transferência não abriu (a última subida não terminou)." : null,
  warning: q.get("warn") === "1" ? "A lista de aparelhos ligados não pôde ser lida: ninguém está ligado até você ligar de novo." : null,
  hotkey_warning: q.get("hk") === "1" ? "outro programa já usa esse atalho." : null,
  paused, hotkey: "Ctrl+Alt+V", ocr: { enabled: true, available: q.get("ocr") !== "0" }, // ?ocr=0 (sem o Tesseract)
  devices: ["p1", "p2", "p3"].map((id) => ({ id, name: snap.peers.find((p) => p.id === id)?.name || id, on: devOn[id], connected: devOn[id] && id !== "p3" })),
});
const thumbSvg = (id) => "data:image/svg+xml;utf8," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96" fill="${id === "c2" ? "#7aa2ff" : "#9ad1b0"}"/><rect x="14" y="20" width="68" height="10" rx="3" fill="#fff" opacity=".8"/><rect x="14" y="40" width="48" height="8" rx="3" fill="#fff" opacity=".6"/><rect x="14" y="58" width="58" height="8" rx="3" fill="#fff" opacity=".6"/></svg>`);
const clipCmd = (cmd, a) => {
  const find = (id) => clipItems.find((i) => i.id === id);
  switch (cmd) {
    case "clip_state": return clipState();
    case "clip_history": {
      if (q.get("fail") === "1") throw "banco ilegível (mock)";
      if (q.get("slow") === "1") return new Promise(() => {});
      const k = mfold(a.query).trim();
      return clipItems.filter((i) => (!a.kind || i.kind === a.kind) && (!k || mfold([i.text, i.name, i.ocr].join(" ")).includes(k)))
        .sort((x, y) => Number(y.pinned) - Number(x.pinned) || y.ts - x.ts).slice(0, a.limit || 100);
    }
    case "clip_thumb": return thumbSvg(a.id);
    case "clip_copy": { const i = find(a.id); if (i) i.ts = Date.now(); return null; }
    case "clip_pin": { const i = find(a.id); if (i) i.pinned = a.pinned; return null; }
    case "clip_delete": clipItems = clipItems.filter((i) => i.id !== a.id); return null;
    case "clip_clear": { const n = clipItems.filter((i) => !i.pinned).length; clipItems = clipItems.filter((i) => i.pinned); return n; }
    case "clip_settings": return { ...clipSettings };
    case "clip_set_settings": Object.assign(clipSettings, a.patch); return { ...clipSettings };
    case "clip_set_paused": paused = a.paused; return null;
    case "clip_device": devOn[a.id] = a.on; return null;
    case "clip_retry": return null;
    case "clip_legacy_undo": lg = null; return null;
    case "clip_legacy_import": {
      const fim = q.get("legacy") === "error" ? "error" : "done";
      lg = "busy";
      if (q.get("legacy") !== "busy") setTimeout(() => { lg = fim; window.__emit({ type: "clip_state" }); }, q.get("slow") === "1" ? 6e4 : 400);
      return null;
    }
  }
  return undefined;
};
const handlers = [];
const calls = [];
window.__mockCalls = calls;
window.__emit = (payload) => handlers.forEach((f) => f({ payload }));
window.__TAURI__ = {
  event: { listen: async (_n, f) => { handlers.push(f); return () => {}; } },
  core: {
    invoke: async (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd.startsWith("clip_")) return clipCmd(cmd, args || {});
      // Lista rápida (scripts/ui-mock/clip-popup.html)
      if (cmd === "popup_rpc") return args.cmd === "choose" ? null : clipCmd("clip_" + args.cmd, args.args || {});
      if (cmd === "snapshot") return JSON.parse(JSON.stringify(snap));
      if (cmd === "take_staged") return [];
      if (cmd === "pick_paths") return ["/home/renan/Documentos/proposta.pdf"];
      if (cmd === "send") return true;
      if (cmd === "update_settings") return args.patch;
      if (cmd === "check_update") return { state: "up_to_date" };
      return null;
    },
  },
};
