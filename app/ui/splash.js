// Popup de atualização. O app grava window.__SPLASH = {mode, status, from, version} antes da página
// carregar (initialization_script) e muda o texto pelo splashSet(); esta janela não tem acesso ao IPC.
(() => {
  const card = document.getElementById("card");
  const status = document.getElementById("status");
  const ver = document.getElementById("ver");
  window.splashSet = (s) => {
    if (s.mode) card.dataset.mode = s.mode;
    if (s.status) status.textContent = s.status;
    if (s.version) ver.textContent = (s.from ? "v" + s.from + " → " : "") + "v" + s.version;
  };
  window.splashSet(window.__SPLASH || {});
})();
