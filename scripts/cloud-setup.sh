#!/usr/bin/env bash
# Prepara a VM das sessões cloud do Claude Code para o RenanDrop (workspace Rust: core + app Tauri).
# Quem chama é o hook SessionStart (.claude/hooks/session-start.sh), dentro da sessão. Idempotente.
# Instala: pacotes de sistema do Tauri (mesma lista do CI), toolchain Rust stable (rustup) e as
# dependências do Cargo.lock (`cargo fetch --locked`). Não compila nada: compilar fica no CI.
# Sem segredo: o projeto não usa registro privado.
set -euo pipefail
log() { printf '\n[cloud-setup] %s\n' "$*"; }

ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
cd "$ROOT"

# ---------- Pacotes de sistema (iguais ao .github/workflows/ci.yml) ----------
PKGS=(build-essential pkg-config libssl-dev libxdo-dev libwebkit2gtk-4.1-dev libgtk-3-dev
  libayatana-appindicator3-dev librsvg2-dev)
if command -v dpkg >/dev/null && command -v apt-get >/dev/null; then
  FALTAM=()
  for p in "${PKGS[@]}"; do dpkg -s "$p" >/dev/null 2>&1 || FALTAM+=("$p"); done
  if [ "${#FALTAM[@]}" -gt 0 ]; then
    SUDO=""
    [ "$(id -u)" -eq 0 ] || { command -v sudo >/dev/null && SUDO="sudo -n"; }
    if [ "$(id -u)" -eq 0 ] || [ -n "$SUDO" ]; then
      log "Instalando pacotes de sistema: ${FALTAM[*]}"
      export DEBIAN_FRONTEND=noninteractive
      # Falha aqui não derruba o setup: o crate `core` compila sem eles; só o `app` (Tauri) precisa.
      { $SUDO apt-get update -qq && $SUDO apt-get install -y -qq --no-install-recommends "${FALTAM[@]}"; } >/dev/null \
        || log "AVISO: pacotes de sistema não instalados (sem permissão, rede ou apt bloqueados); o crate app (Tauri) pode não compilar nesta VM"
    else
      log "AVISO: sem root/sudo; faltam pacotes de sistema (${FALTAM[*]}); o crate app (Tauri) pode não compilar nesta VM"
    fi
  fi
else
  log "AVISO: sem apt-get; pacotes de sistema do Tauri não verificados"
fi

# ---------- Rust (stable via rustup; o repo não fixa toolchain) ----------
# Cargo.lock é versão 4 (cargo >= 1.78): um cargo velho de pacote do sistema (ex.: 1.75 do apt) não serve,
# por isso o rustup do usuário vem primeiro no PATH e instala a stable mesmo que já exista outro cargo.
export PATH="$HOME/.cargo/bin:$PATH"
if ! [ -x "$HOME/.cargo/bin/rustup" ]; then
  log "Instalando rustup"
  curl -fsSL --proto '=https' --tlsv1.2 https://sh.rustup.rs -o "${TMPDIR:-/tmp}/rustup-init-cloud.sh" \
    || { echo "[cloud-setup] ERRO: não consegui baixar o rustup (https://sh.rustup.rs bloqueado?)." >&2; exit 1; }
  sh "${TMPDIR:-/tmp}/rustup-init-cloud.sh" -y --profile minimal --default-toolchain none --no-modify-path >/dev/null
  rm -f "${TMPDIR:-/tmp}/rustup-init-cloud.sh"
fi
if ! RUSTUP_OUT="$(rustup toolchain install stable --profile minimal --no-self-update 2>&1)"; then
  printf '%s\n' "$RUSTUP_OUT" | tail -5 >&2
  echo "[cloud-setup] ERRO: não consegui instalar a toolchain stable (static.rust-lang.org bloqueado?)." >&2
  exit 1
fi
rustup default stable >/dev/null 2>&1 \
  || { echo "[cloud-setup] ERRO: rustup default stable falhou." >&2; exit 1; }
log "$(cargo --version)"
# O shell da sessão não lê ~/.bashrc: o PATH vai pelo arquivo de ambiente da sessão (sem duplicar).
if [ -n "${CLAUDE_ENV_FILE:-}" ] && ! grep -qs '# cloud-setup: cargo' "$CLAUDE_ENV_FILE"; then
  echo "export PATH=\"$HOME/.cargo/bin:\$PATH\"  # cloud-setup: cargo" >> "$CLAUDE_ENV_FILE"
fi

# ---------- Dependências do Cargo.lock (só baixa; não compila) ----------
# Só o alvo da própria VM: sem os crates de Windows/macOS, que só pesam o download.
cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')" >/dev/null
log "Dependências do Cargo.lock baixadas"

log "Pronto."
