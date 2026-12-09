# RenanDrop

Envio de arquivos entre PCs (Linux/Windows) e Android pela rede local ou Tailscale. Workspace Rust (`core`, `app` Tauri) + app Android Kotlin em `android/`. Visão geral no `README.md`; verificação por área em `.claude/skills/verificar-index.md`. Repositório público: nenhum segredo entra.

## Ambiente cloud

- Sessões cloud usam o ambiente "Padrão" de claude.ai/code, sem variável nem segredo. O preparo roda no hook SessionStart (`.claude/hooks/session-start.sh` → `scripts/cloud-setup.sh`, timeout 600 s); log em `/tmp/cloud-setup.log`, pronto quando o hook devolve `[cloud-setup] Pronto.` (se falhar, devolve `[cloud-setup] FALHOU` e a sessão segue).
- O setup instala os pacotes de sistema do Tauri (mesma lista do CI: GTK, WebKit2GTK 4.1, libxdo, ayatana, rsvg), o rustup com a toolchain stable (o `Cargo.lock` é versão 4; o cargo antigo do sistema não serve) e baixa as dependências (`cargo fetch --locked`). Não compila nada.
- Provado em HOME limpo (Linux): instalar rustup + stable e `cargo fetch`/`cargo metadata --locked`, duas vezes seguidas. Não provado na VM real: instalar os pacotes de sistema (precisa de root/apt na VM) e compilar o workspace.
- Não provado na VM: `cargo test`, `cargo clippy`, `cargo check` e `cargo build` (compilar o crate `app` pede os pacotes de sistema acima). Até uma sessão cloud provar, a suíte do workspace roda só no CI do PR (`.github/workflows/ci.yml`); a linha "Roda na VM:" só deve ser escrita depois dessa prova.
- Não dá para verificar na nuvem: janela do app, bandeja, gaveta da borda (X11/Windows), menu de contexto do Nemo, instalador, app Android em aparelho/emulador, Tailscale real e tudo que pede login.
- Proibido na nuvem: `scripts/release.sh`, `gh release`, `gh secret`, disparar `release.yml`, e qualquer uso da chave `ed25519` ou da keystore Android (nunca existem na VM). Release e publicação só pelo fluxo do `docs/release.md`.
- Detalhes do preparo: skill `verificar-ambiente-cloud`.
