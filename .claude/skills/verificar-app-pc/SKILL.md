---
name: verificar-app-pc
description: Verifica o app do PC do RenanDrop (Tauri: janela, bandeja, instância única, --send/menu de contexto Nemo, fila, configurações, pastas liberadas, tema, versão, RAM parado, gaveta da borda). Use ao mexer em app/ (src, ui, scripts, tauri.conf.json) antes de commit ou PR.
---

# Verificar app do PC (RenanDrop)

Rode da raiz do repositório. Sempre filtre a saída. `/home` costuma estar quase cheio: apague `target/debug` ao terminar.

1. **Compila**: `cargo build -p renandrop 2>&1 | tail -3` (sem warnings); `cargo clippy -p renandrop -- -D warnings`; `for f in app/ui/*.js; do node --check $f; done`. Mudou algo em `app/ui/`? Dê `touch app/src/main.rs` antes de compilar, senão o binário segue com os arquivos antigos embutidos.
2. **Duas instâncias sob Xvfb** (`Xvfb :99 &`, `DISPLAY=:99`): perfis, portas e `--ctrl-port` separados e `--no-integration` (não escreve no HOME):
   `renandrop --profile <A> --port 47821 --ctrl-port 47819 --name "PC Casa" --recv <rA> --no-integration` e a B com 47831/47820/"Notebook".
   Nunca use `pkill -f renandrop` (mata o próprio shell); use `pkill -x renandrop`.
3. **Fluxo mínimo**: os dois aparecem como cartões "Não pareado" na grade → Parear → o mesmo código de 6 dígitos nos dois → "É o mesmo código" nos dois → cartões "Pronto".
   - **Arrastar até o cartão**: `xdotool` arrastando um arquivo (fonte GTK, como no item da gaveta) até o cartão do pareado → só ele fica destacado → soltar envia só para ele; soltar fora dos cartões abre "Enviar para…". Em escala 2 (`GDK_SCALE=2`) o cartão destacado tem de ser o que está sob o cursor (no Linux o x/y já vem lógico; só o Windows divide pelo `scale_factor`). Sem compilar: `scripts/ui-mock/` + Chromium headless (`?upd=1` mostra o aviso de versão nova e `?upd=2` a instalação em curso; `?scene=drag|send|menu|sendmenu|settings|pair|discard|discarditems`) gera os prints; `scripts/ui-mock/index.html` duplica `app/ui/index.html` e precisa acompanhar.
4. **Menu de contexto / --send**: `renandrop --profile <B> --ctrl-port 47820 --no-integration --send <arquivo> <pasta>` com a instância B viva abre os itens preparados na janela dela (não cria outra instância). abre o painel "Enviar para…"; Enviar → "Recentes" mostra progresso, MB/s e rota; ao concluir os itens preparados NÃO reaparecem; o arquivo chega em `<rA>` com hash igual (`sha256sum`).
5. **Configurações**: mudar o tema aplica na hora; clicar no fundo escuro com alteração abre "Descartar alterações?"; Descartar reverte o tema; salvar persiste.
6. **Versão**: canto inferior direito `v<versão> · dd/mm/aaaa HH:mm` em todas as telas, sem cobrir botões. `app/version.json`, `app/Cargo.toml`, `app/tauri.conf.json` e `Cargo.lock` com a mesma versão.
7. **RAM parado** (release, `--hidden`): `ps -o rss= -p <pid>` somando os processos filhos (`pgrep -P`); meta < 50 MB. Com janela aberta mede-se à parte e diz-se no PR.
8. **Integração**: sem `--no-integration`, em HOME temporário (`HOME=<tmp> XDG_DATA_HOME=...`), o `renandrop.nemo_action` deve existir com `Exec="…/renandrop" --send %F`. Windows: `PATH=<dir com llvm-rc falso>:$PATH cargo clippy -p renandrop --target x86_64-pc-windows-msvc --examples -- -D warnings` (o `tauri-winres` exige `llvm-rc`; um script que só faz `touch` no arquivo de `/fo` basta para check, que não linka).

9. **Atualizações** (bloco "Atualizações" nas configurações, engrenagem com ponto de aviso): `cargo test -p renandrop` (10 testes do atualizador). Teste real em build debug com `RENANDROP_UPDATE_URL=file://<latest.json falso>` e `RENANDROP_UPDATE_PUBKEY=<chave de TESTE>`; o fluxo completo está em `verificar-release`. A opção "Procurar atualizações automaticamente" persiste; com instalação em curso Cancelar/Salvar/✕/clique fora não fecham.
10. **Pastas liberadas** (Configurações › Pastas liberadas e item "Pode navegar nas pastas liberadas" no ⋯ do aparelho pareado): com uma pasta FICTÍCIA no scratchpad e um `renandrop-cli serve` como "celular" (comandos `roots <pcId>`, `ls <pcId> <rootId> [caminho]`, `pull <pcId> <rootId> <caminho>`):
   - antes de ligar "Pode navegar", `roots` responde `este aparelho não tem acesso às pastas do PC`; ligar abre o modal de confirmação com o número de pastas;
   - "Liberar pasta…" abre o seletor nativo; a lista mostra nome e caminho; Revogar tira a pasta da lista e `ls` passa a responder `pasta não liberada`;
   - `pull` de um arquivo aparece em "Recentes" como "Baixado pelo aparelho: <nome>" com hash igual; `pull ../x` responde `caminho inválido`;
   - liberar a pasta do perfil ou uma de dentro dele é recusado; liberar uma pasta acima do perfil esconde o perfil da listagem.
   xdotool perde letras ao digitar caminhos longos sob Xvfb: use o seletor por cliques ou o CLI.

10. **Gaveta da borda** (Linux X11 em GTK `app/src/edge/ui.rs`; Windows em Direct2D `app/src/edge/win.rs`; lógica comum em `app/src/edge/common.rs`; desenho em `docs/borda-da-tela.md`):
    - Windows: não há como rodar aqui. Push e leia o job `gaveta da borda (Windows, ponta a ponta)` do CI (`scripts/e2e-gaveta-windows.py` + `app/examples/win_drag.rs`, arraste OLE real); artefato com prints, logs e `resultado.json` (`gh run download <id>`). Esperado: todos os cenários `ok`, SHA igual, "fora" com `DROPEFFECT_NONE`, `tempos.faixa_ms`/`gaveta_ms` ≤ 16 e `fundo` ("acrílico" = o DWM aceitou; no runner ele aparece opaco). Clippy cruzado local: `--bins --examples` (só `--examples` não checa o binário).
    - Receptor com `--no-edge` (senão as duas instâncias abrem gaveta) e, para ver a confirmação, `"auto_accept": false` no `config.json` do perfil dele. Precisa de um gerenciador de janelas (`metacity`) no Xvfb.
    - Fonte de arraste: uma janela GTK com `drag_source_set` e `text/uri-list` (ou o Nemo); `xdotool mousedown 1`, mover em passos e ir até `x = largura-3`. A faixa (6 px) só "entra" com movimento depois de aparecer: mexa 2 px algumas vezes em cima dela.
    - A gaveta GTK é criada escondida quando o app abre e abre na hora. Ela existe sempre como janela X, então conte só as visíveis.
    - Esperado: faixa → gaveta "Enviar para <arquivo>" só com pareados → "Soltar para enviar" no cartão → soltar → "Confirme no <aparelho>" → Aceitar no receptor → "N% · X MB/s" com barra → "Entregue ✓" verde → janela some ~2,5 s depois (`--onlyvisible` vazio). Hash igual no `--recv` do receptor.
    - Borda: um segundo arraste abre limpo (sem o envio anterior); arraste curto e arraste logo depois de abrir o app (página ainda carregando) não deixam faixa na tela; RAM parada pelo PSS (`/proc/<pid>/smaps_rollup`) do PID guardado ao subir (sem filhos WebKit; ~26 MB em debug); soltar fora dos cartões não envia; aparelho fora do ar aparece apagado e não aceita.
    - Com a gaveta fechada, a RAM parado (item 7) não muda.

Imprima prints com `import -window root`. Falha de pareamento ou hash: capture o log (`<perfil>/../*.log`) antes de afirmar causa.
