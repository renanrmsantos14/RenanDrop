# Spec: gaveta da borda no Windows

## Objetivo
No Windows, arrastar um arquivo do Explorer até a borda direita da tela abre a mesma gaveta do Linux: cartões dos aparelhos pareados; soltar num cartão envia pelo `Engine::send`, com "Confirme no …", progresso e "Entregue ✓".

## Fora de escopo
- Arquivo virtual (anexo do Outlook, `CFSTR_FILEDESCRIPTOR`), texto e links: decidido com o Renan, fica para depois.
- Configuração de lado/monitor (etapa 2 do plano do doc), macOS e Wayland.
- Teste no notebook `Betinhos-Renan` (o Renan pediu para não usar): a prova é no runner Windows do GitHub Actions.

## Comportamento (igual ao Linux, `app/src/edge/ui.rs`)
- Detecção: gancho `WH_MOUSE_LL` numa thread própria só lê botão e posição. Com o botão esquerdo pressionado e deslocamento maior que `SM_CXDRAG/SM_CYDRAG`, ao chegar a ≤ 40 px da borda direita do monitor do ponteiro, mostra a faixa de 6 px. Soltar o botão sem nada pendente esconde a faixa.
- Janela: `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED`, criada uma vez e escondida; não rouba o foco nem aparece na barra de tarefas.
- Soltar: `RegisterDragDrop` com `IDropTarget` próprio; só `CF_HDROP`. `DragEnter` na faixa abre a gaveta (320 px); `DragOver` destaca o cartão sob o ponteiro e devolve `DROPEFFECT_COPY` só sobre um cartão; `Drop` envia ao aparelho do cartão; fora de cartão devolve `DROPEFFECT_NONE`.
- Estados do cartão, textos, tema claro/escuro (do sistema), cores, avatar, barra de progresso e fechamento automático: os mesmos do Linux. A lógica que não é desenho (texto do subtítulo, `is_phone`, `fmt_bytes`, `failed`, cores, versão) passa a ser compartilhada entre Linux e Windows.
- Desenho: Direct2D + DirectWrite num DIB 32 bits, aplicado com `UpdateLayeredWindow` (alfa por pixel, bordas arredondadas), padrão de overlays nativos no Windows. Sem WebView.
- `--no-edge` continua desligando.

## Cenários de aceite
1. Arraste de arquivo do Explorer até a borda direita → faixa aparece → ao entrar, gaveta abre com os aparelhos.
2. Soltar num cartão → "Confirme no <aparelho>" → aceito → progresso → "Entregue ✓"; arquivo chega com SHA-256 igual.
3. Soltar fora de cartão → gaveta fecha, origem recebe "não copiado" (nenhum envio).
4. Arraste de janela ou seleção de texto que passa na borda → faixa pode piscar e some ao soltar; nada é enviado.
5. Linux: fluxo da gaveta GTK igual ao de antes (regressão).
6. Memória parado no Windows registrada (Working Set / Private Bytes) e comparada com a janela principal.

## Dependências do que muda
- `app/src/edge.rs` (`spawn`, `on_event`) e `app/src/edge/ui.rs`: ganham o caminho Windows e o módulo compartilhado; o Linux é o cenário 5.
- `app/Cargo.toml`: dependência `windows` só em `cfg(windows)`.
- `.github/workflows/ci.yml`: job Windows novo com o teste ponta a ponta.

## Irreversível
Nada (sem dado, schema ou publicação).
