"use strict";
// Utilidades compartilhadas pela janela principal (app.js) e pela gaveta da borda (edge.js).
function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "text") el.textContent = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "checked" || k === "value" || k === "disabled" || k === "hidden") el[k] = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat()) if (kid != null && kid !== false) el.append(kid);
  return el;
}
const $ = (id) => document.getElementById(id);
const base = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p;

function fmtBytes(n) {
  if (!n) return "0 B";
  const u = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(n) / Math.log(1024)), u.length - 1);
  const v = n / 1024 ** i;
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${u[i]}`.replace(".", ",");
}
const SP = "America/Sao_Paulo";
function fmtDate(d) {
  return new Intl.DateTimeFormat("pt-BR", { timeZone: SP, day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit", hour12: false }).format(d).replace(",", "");
}

function applyTheme(t) {
  const el = document.documentElement;
  if (t === "light" || t === "dark") el.dataset.theme = t;
  else delete el.dataset.theme;
}
/** Selo de versão do canto: `v0.0.1 · dd/mm/aaaa HH:mm`. */
function showVersion(v) {
  v = v || {};
  $("build-version").textContent = `v${v.version || "0.0.0"} · ${v.built ? fmtDate(new Date(v.built)) : ""}`;
}
