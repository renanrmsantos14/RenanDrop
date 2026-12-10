---
name: verificar-ambiente-cloud
description: "Verifica o preparo das sessões cloud do RenanDrop: scripts/cloud-setup.sh, hook SessionStart, .claude/settings.json, .gitattributes, seção Ambiente cloud do CLAUDE.md. Use após mudar esses arquivos, a lista de pacotes do CI ou o toolchain Rust, ou quando pedirem para testar o ambiente cloud."
---

# Verificar ambiente cloud (RenanDrop)

Rode da raiz. Tudo em HOME e pasta descartáveis com sufixo do projeto (`/tmp/cloud-renandrop-*`); outras sessões testam ao mesmo tempo. Nunca rode `cargo test/build` aqui: o setup só baixa dependências (`cargo fetch`), e compilar é do CI. Antes, `free -m` (abaixo de ~4 GB, pare). O primeiro run baixa ~1 GB (toolchain + crates) e leva alguns minutos: rode em segundo plano (`run_in_background`).

1. **Sintaxe e CRLF**: `bash -n scripts/cloud-setup.sh .claude/hooks/session-start.sh`; `python3 -c "import json;json.load(open('.claude/settings.json'))"`; `file scripts/cloud-setup.sh` sem "CRLF"; `.gitattributes` com `*.sh text eol=lf`.
2. **Setup em HOME limpo** (PATH sem `~/.cargo/bin`, para provar a instalação do rustup; `/usr/bin/cargo` antigo no PATH é caso real e não pode ser usado):
   `T=/tmp/cloud-renandrop-home; rm -rf $T; mkdir -p $T; env -i HOME=$T PATH=/usr/local/bin:/usr/bin:/bin TMPDIR=$T CLAUDE_ENV_FILE=/tmp/cloud-renandrop-env bash scripts/cloud-setup.sh`
   Esperado: exit 0, `[cloud-setup] cargo 1.xx`, `Dependências do Cargo.lock baixadas`, `Pronto.`. Segunda execução igual (exit 0, sem reinstalar) e `/tmp/cloud-renandrop-env` com **uma** linha `# cloud-setup: cargo`. `git status` não pode mostrar `Cargo.lock` alterado (o `--locked` falha se mudar).
3. **Hook**: `CLAUDE_CODE_REMOTE=true CLAUDE_PROJECT_DIR=$PWD CLAUDE_ENV_FILE=/tmp/cloud-renandrop-env HOME=$T bash .claude/hooks/session-start.sh; echo $?` → exit 0, última linha `[cloud-setup] …` (log em `/tmp/cloud-setup.log`). Sem `CLAUDE_CODE_REMOTE`: sem saída, exit 0. Falha forçada (`PATH=/nada` ou `scripts/cloud-setup.sh` apontando para um exit 1 numa cópia): exit 0 e `[cloud-setup] FALHOU`.
4. **Sem root**: sem sudo/apt o setup deve avisar `AVISO: … pacotes de sistema` e seguir (não é erro); o `core` compila sem eles, o `app` Tauri não.
5. **Lista de pacotes**: a lista `PKGS` do `scripts/cloud-setup.sh` tem de ser igual à do passo "Dependências do Tauri" do `.github/workflows/ci.yml` e do `release.yml`.
6. **CLAUDE.md**: seção "Ambiente cloud" sem linha `Roda na VM:` enquanto nenhuma sessão cloud tiver compilado o workspace; ao provar, acrescente a linha citando só o que rodou de verdade.
7. **Segredos**: `git ls-files | rg -i '\.(pem|jks|keystore|key|env)$|(^|/)\.env'` vazio (o repo é público); o log do setup não tem token.

**Prova final** (só depois do merge, sessão cloud nova no ambiente "Padrão", `baseBranch: "origin/main"`): o contexto da sessão traz `[cloud-setup] Pronto.` do hook e `/tmp/cloud-setup.log` termina nela, `cargo --version` ≥ 1.78 no shell da sessão, `dpkg -s libwebkit2gtk-4.1-dev` ok. Depois: `cargo check -p renandrop-core` e `cargo check -p renandrop`; se passarem, escreva a linha `Roda na VM:` no CLAUDE.md. Nunca rode release, `gh secret` nem use chave de assinatura na nuvem.
