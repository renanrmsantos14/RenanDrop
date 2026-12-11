---
name: verificar-area-de-transferencia
description: Verifica a área de transferência do RenanDrop (histórico, canal entre aparelhos, captura e aplicação no PC, OCR, lista rápida, importação do RenanClip antigo, lista única da janela). Use ao mexer em core/src/clip, app/src/clip, app/ui, scripts/e2e-clip-* ou scripts/ui-mock antes de commit ou PR.
---

# Verificar a área de transferência (RenanDrop)

Rode da raiz do repositório; filtre a saída. Só perfis de teste e pastas temporárias: nunca `~/.config/RenanDrop`, o banco do RenanClip instalado nem um aparelho pareado de verdade.

1. **Núcleo (rápido, obrigatório)**: `cargo test -p renandrop-core --test clip --test clip_legado 2>&1 | grep -E "^test |test result|panicked"`. `core/tests/clip.rs` sobe motores reais: entrega nos dois sentidos, não pareado e desligado recusados, religar não manda o passado, sem repasse a terceiros, lista ilegível = ninguém, pausa, eco, versão antiga. `clip_legado.rs` cobre a importação do histórico antigo. Os testes de unidade de `core/src/clip/*` rodam com `cargo test -p renandrop-core`.
2. **Interface**: `for f in app/ui/*.js scripts/ui-mock/*.js; do node --check $f; done`. Prints do mock, sem build: `chrome-headless-shell --no-sandbox --allow-file-access-from-files --window-size=960,680 --virtual-time-budget=4000 --screenshot=<png> "file://$PWD/scripts/ui-mock/index.html?scene=<cena>"`. Parâmetros: `scene` = drag, menu, add, send, copied, files, search, nosearch, legacy, legacygo, clear, settings (`&scroll=1`), pair, offer, discard, empty; `cs` = active|paused|standby|error|off; `items=0`; `fail=1`; `slow=1`; `legacy` = found|running|busy|done|error; `theme=dark`; `warn=1`; `hk=1`. Confira também a largura mínima (`--window-size=420,680`): o rótulo "Área de transferência" do cartão quebra só entre palavras. Leia o print.
3. **Ponta a ponta no CI (não rode local)**: job `clip-linux-e2e` (`scripts/e2e-clip-linux.py`: dois apps em dois Xvfb, texto e imagem por xclip, sem eco, pausa, OCR, lista rápida pelo atalho com print, subida que morre não vira ciclo) e `clip-windows-e2e` (`scripts/e2e-clip-windows.py`: um lado é o app, o outro o `renandrop-cli --clip`, porque a área é única por sessão). Ambos rodam depois `scripts/e2e-clip-legado.py` (RenanClip v0.0.16 real; recusa rodar fora do GitHub Actions porque mexe na trava e no início automático do RenanClip). Leia com `ci_logs`; artefatos `clip-linux-e2e` e `clip-windows-e2e` têm logs e print.
4. **CLI à mão (opcional)**: dois `renandrop-cli serve --clip --profile <tmp> --port <porta> --no-discovery`; comandos `clip-copy <texto>`, `clip-list [busca]`, `clip-peer <id> on|off`, `clip-pause on|off`, `clip-status` (lista completa no cabeçalho de `core/src/bin/cli.rs`). Perfis e portas separados.
5. **Android**: ver `verificar-app-android` (a lista única e o bloco rápido têm prints em `scripts/android-prints.sh`).

## Armadilhas reais
- Mudou `app/ui/`: `touch app/src/main.rs` antes de compilar, senão o binário traz os arquivos antigos.
- No Linux os dois apps precisam de display próprio (`:90`, `:91`) e `GDK_BACKEND=x11`; sem isso o atalho global e o print falham. OCR exige `tesseract` com `por` e `eng`; o teste usa `RENANDROP_TEST_OCR_DELAY` para a fila ser observável.
- Script de teste recém-escrito e executado em seguida pode falhar com ETXTBSY (outro processo herdou o descritor): tente de novo.
- Copiar em A e ler em B precisa de `until(...)`: a entrega é assíncrona; nunca durma um tempo fixo.
- "Pronto" na janela só com print do mock lido ou do CI; build verde não prova interface.
