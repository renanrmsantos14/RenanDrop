"use strict";
// Tauri falso: devolve um snapshot fixo e guarda os ouvintes de "rd" para a cena disparar eventos.
const q = new URLSearchParams(location.search);
const now = Date.now();
const snap = {
  id: "me", port: 47821, tailscale: q.get("ts") || "ok", pending: [],
  version: { version: "0.0.9", built: "2026-12-08T11:30:00Z" },
  update: { state: q.get("upd") === "1" ? "available" : "idle", version: "0.0.10" },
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
const handlers = [];
const calls = [];
window.__mockCalls = calls;
window.__emit = (payload) => handlers.forEach((f) => f({ payload }));
window.__TAURI__ = {
  event: { listen: async (_n, f) => { handlers.push(f); return () => {}; } },
  core: {
    invoke: async (cmd, args) => {
      calls.push([cmd, args]);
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
