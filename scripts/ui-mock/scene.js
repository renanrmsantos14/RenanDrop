"use strict";
// Cena escolhida por ?scene=: dispara os mesmos eventos/cliques que o usuário faria.
(async () => {
  // Prints não podem pegar animação pela metade.
  document.head.append(Object.assign(document.createElement("style"), { textContent: "*,*::before,*::after{animation:none!important;transition:none!important}" }));
  const scene = new URLSearchParams(location.search).get("scene");
  await new Promise((r) => setTimeout(r, 300));
  const card = (id) => document.querySelector(`[data-peer="${id}"]`);
  const center = (el) => { const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; };
  if (scene === "drag") window.__emit({ type: "drag", over: true, ...center(card("p1")) });
  if (scene === "menu") card("p2").querySelector(".more").click();
  if (scene === "add") card("p1").parentElement.lastElementChild.click();
  if (scene === "send") window.__emit({ type: "drop", paths: ["/home/renan/Documentos/proposta.pdf", "/home/renan/Imagens/foto-01.jpg", "/home/renan/Projetos/site"], x: 5, y: 700 });
  if (scene === "sendmenu") document.getElementById("btn-send").click();
  if (scene === "discarditems") { window.__emit({ type: "drop", paths: ["/home/renan/Documentos/proposta.pdf", "/home/renan/Imagens/foto-01.jpg"], x: 5, y: 700 }); await new Promise((r) => setTimeout(r, 50)); document.getElementById("modal-host").dispatchEvent(new MouseEvent("mousedown")); }
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  if (scene === "copied") [...document.querySelectorAll(".pill-btn")].find((b) => b.textContent === "Copiados").click();
  if (scene === "files") [...document.querySelectorAll(".pill-btn")].find((b) => b.textContent === "Arquivos").click();
  if (scene === "search" || scene === "nosearch") { const i = document.getElementById("q"); i.value = scene === "search" ? "boleto" : "zzzz"; i.dispatchEvent(new Event("input")); }
  // ?scene=legacy&legacy=found (pergunta) e ?scene=legacygo&legacy=found|busy|error (andamento e resultado)
  if (scene === "legacy" || scene === "legacygo") [...document.querySelectorAll("#notices .btn")].find((b) => /RenanClip|Acompanhar/.test(b.textContent))?.click();
  if (scene === "legacygo") { await wait(50); [...document.querySelectorAll(".modal-actions .btn")].find((b) => b.textContent === "Trazer e encerrar")?.click(); }
  if (scene === "clear") document.getElementById("clear-recent").click();
  if (scene === "settings" && location.search.includes("scroll=1")) setTimeout(() => document.getElementById("clip-settings")?.scrollIntoView(), 500);
  if (scene === "settings") document.getElementById("btn-settings").click();
  if (scene === "pair") window.__emit({ type: "pair_prompt", req_id: "r1", peer_name: "Sala de reunião", code: "482913", outgoing: true });
  if (scene === "offer") window.__emit({ type: "offer", tid: "x1", peer_name: "PC Casa", summary: "IMG_2041.jpg e mais 3", files: 4, total: 66e6 });
  if (scene === "discard") { document.getElementById("btn-settings").click(); await new Promise((r) => setTimeout(r, 50)); const i = document.getElementById("f-name"); i.value = "Outro nome"; i.dispatchEvent(new Event("input")); document.getElementById("overlay").dispatchEvent(new MouseEvent("mousedown")); }
})();
