# Gaveta na borda da tela

Arrastar qualquer arquivo (do gerenciador de arquivos, do navegador, de qualquer programa) até a
borda direita da tela abre uma gaveta com os aparelhos pareados. Soltar em cima de um envia na hora,
com progresso na gaveta e confirmação no aparelho.

Estado: **funcionando no Linux X11** (`app/src/edge.rs`, `app/src/edge/ui.rs`) e **no Windows**
(`app/src/edge/win.rs`, provado no runner do GitHub Actions). macOS e Wayland estão descritos aqui,
mas não foram implementados.

![Arraste até a borda, soltar no celular, confirmar e entregar](features/borda-da-tela/prints/arraste.gif)

## 1. Como funciona, em uma frase por peça

| Peça | O que faz | Onde |
|---|---|---|
| Detector | Percebe que *algum* programa começou um arraste, sem varrer nada enquanto ninguém arrasta | `edge.rs`, `mod x11` |
| Faixa | Janela GTK nativa de 6 px na borda direita do monitor onde está o ponteiro, sempre por cima | `edge/ui.rs` |
| Gaveta | A mesma janela, deslizada para dentro (320 px), com os aparelhos pareados (GTK + cairo, sem WebView) | `edge/ui.rs` |
| Envio | Soltar num cartão chama o comando `send` que a janela principal já usa (`Engine::send`) | `main.rs`, `core/src/engine.rs` |
| Confirmação | A oferta (`offer`) do protocolo; o aparelho aceita ou recusa | `docs/protocolo.md` |

Nada de rede é novo: a gaveta é só outra forma de escolher arquivo e destino.

## 2. Detectar o arraste na borda

O problema: uma janela só recebe eventos de arrastar quando o ponteiro já está **sobre ela**. Uma
janela sempre visível na borda resolveria, mas fica no caminho (cobre barras de rolagem, painéis,
cantos de tela) e consome memória o tempo todo. Por isso o desenho é: **detectar o início do arraste
de forma barata e só então mostrar a faixa**.

### Linux X11 (implementado)

- Todo arraste entre programas usa o protocolo XDND, e quem inicia um arraste se torna dono da
  seleção `XdndSelection`.
- Com a extensão XFixes (`XFixesSelectSelectionInput`), o X avisa a cada troca de dono dessa seleção.
  A thread `edge-x11` fica parada em `XNextEvent`, sem consumir CPU.
- Ao receber o aviso, confere se há botão do mouse pressionado (`XQueryPointer`). Se não houver, era
  só alguém tomando a seleção, não um arraste.
- Durante o arraste, consulta o ponteiro a cada 50 ms só para saber quando o botão foi solto (o X
  não avisa o fim do arraste a quem não participa dele).
- No início cria a faixa; no fim avisa a gaveta, que fecha sozinha se não houver envio em curso.
- Funciona com qualquer programa que fale XDND: Nemo, Nautilus, Dolphin, Firefox, Chrome, GTK e Qt.
- Dependência nova: `x11-dl` (carrega `libX11`/`libXfixes` em tempo de execução, nada a linkar).

### Linux Wayland (não implementado; hoje desliga sozinho)

O Wayland não deixa um programa ver arrastes dos outros nem escolher a posição da própria janela.
Caminhos, do melhor para o pior:

1. **wlroots e KDE (Sway, Hyprland, Plasma):** janela `wlr-layer-shell` ancorada na borda direita
   (biblioteca `gtk-layer-shell`). Uma faixa de 1–2 px sempre presente, que vira alvo de arrastar,
   resolve a detecção sem precisar enxergar o arraste dos outros. Custo: a faixa existe o tempo todo
   (o WebView só nasce quando algo entra nela).
2. **GNOME:** não tem layer-shell. Exige uma extensão de GNOME Shell que mostre a faixa e repasse o
   arraste, ou rodar o RenanDrop em XWayland (`GDK_BACKEND=x11`), que só enxerga arrastes de
   programas também em XWayland.
3. O protótipo detecta `WAYLAND_DISPLAY` e não liga a gaveta (registra no log), em vez de falhar no
   meio do caminho.

### Windows (implementado: `app/src/edge/win.rs`)

- **Detecção:** gancho `WH_MOUSE_LL` numa thread própria, só botão e posição (nunca teclado), O(1)
  por evento. Com o botão esquerdo pressionado, deslocamento maior que `SM_CXDRAG` e o ponteiro a
  ≤ 40 px da borda direita da área de trabalho (não a divisa entre dois monitores), mostra a faixa.
  Arraste de janela ou seleção de texto também mostra a faixa; ela some ao soltar o botão.
- **Janelas:** duas, `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE`, criadas e desenhadas uma vez
  escondidas na inicialização (pré-aquecidas). A **faixa** (6 px, altura do monitor) é `WS_EX_LAYERED`, um DIB
  na cor de destaque do usuário (`AccentColor` do DWM) que pulsa pela opacidade. O **painel** (320 px) flutua
  dentro da área de trabalho (`rcWork`, sem cobrir a barra de tarefas) com 12 px de margem e desliza da borda
  em 120 ms (ease-out), com o primeiro quadro no mesmo tick do `DragEnter`.
- **Visual Windows 11:** acrílico do sistema (`DWMSBT_TRANSIENTWINDOW` + `DwmExtendFrameIntoClientArea(-1)`),
  cantos `DWMWCP_ROUND`, modo escuro do DWM conforme `AppsUseLightTheme`. O DWM só mostra o acrílico em janela
  ativa: `WM_NCACTIVATE` é repassado como "ativa" sem ativar a janela. Sem acrílico (Windows 10, DWM recusou)
  o fundo é sólido no tom do tema. Direct2D num `ID2D1HwndRenderTarget` com alfa pré-multiplicado; fontes
  Segoe UI Variable Text (reserva Segoe UI) e ícones Segoe Fluent Icons (reserva Segoe MDL2 Assets). Sem WebView.
- **Tempos** (QPC, logados como `edge-timing faixa_ms=..` e `gaveta_ms=..`): no runner do Actions, build debug,
  gatilho → faixa 0,6–0,7 ms e `DragEnter` → primeiro quadro do painel 2,8–3,4 ms (meta ≤ 16 ms). No runner o
  DWM aceita o acrílico mas desenha a cor de reserva opaca; o desfoque só se vê em Windows real.
- **Soltar:** `RegisterDragDrop` com `IDropTarget` próprio, só `CF_HDROP` (arquivo real). Anexo do
  Outlook (`CFSTR_FILEDESCRIPTOR`) fica para depois.
- **Prova:** job `windows-e2e` do CI (`scripts/e2e-gaveta-windows.py` + `app/examples/win_drag.rs`,
  que faz um `DoDragDrop` real com `SendInput`). Prints em `docs/features/gaveta-windows/prints/`; o
  e2e falha se algum tempo passar de 16 ms.
- Antivírus às vezes olha torto para ganchos globais de mouse; o binário assinado ajuda.

### macOS (não implementado)

- **Detecção:** o `NSPasteboard(name: .drag)` muda de `changeCount` a cada arraste novo. Um monitor
  global `NSEvent.addGlobalMonitorForEvents(matching: .leftMouseDragged)` (não exige permissão de
  acessibilidade para eventos de mouse) confere o `changeCount`; se mudou, há arraste e a faixa
  aparece. O fim vem de `.leftMouseUp`.
- **Janela:** `NSPanel` com `.nonactivatingPanel`, nível `.floating` (ou `.statusBar`),
  `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]` para aparecer em todos os
  espaços e sobre apps em tela cheia; `registerForDraggedTypes([.fileURL])`.
- Depende de código Objective-C/Swift via `objc2`; o Tauri não expõe esses tipos de janela.

## 3. A janela fina sempre por cima

- **GTK nativo, sem WebView** (padrão de mercado para esse tipo de painel: Dropover, Yoink e o
  "Quick Share" do Windows usam widgets nativos). A janela é criada uma vez, escondida, no mesmo
  processo e thread do Tauri; o arraste só a mostra. Abre na hora e custa poucos MB (seção 7).
  A primeira versão usava uma página HTML/JS num WebView pré-carregado: abria na hora, mas custava
  99–118 MB parado.
- Tipo `Dock` no GTK (`set_type_hint`): o gerenciador de janelas a mantém por cima, sem borda, sem
  barra de tarefas e sem roubar o foco do programa de onde o arraste saiu.
- Sempre com **320 px de largura** (`set_size_request`; com `set_resizable(false)` o GTK ignora
  `resize`): recolhida, só os primeiros 6 px ficam dentro da tela; aberta, a janela inteira desliza
  para dentro. Abrir **move**, não redimensiona, porque redimensionar no meio de um arraste faz o X
  mandar um "saiu" falso seguido de "entrou", e a gaveta piscava.
- Fica na borda direita do monitor onde está o ponteiro, na altura toda dele.
- Soltar é o XDND do próprio GTK (`drag_dest_set` com `text/uri-list`): a lista de caminhos vem no
  `drag-data-received` e vai direto para `Engine::send`. O progresso chega pelos `Event::Transfer`
  do motor, repassados à thread principal (`edge::on_event`).
- Cores claras/escuras seguem a configuração de tema do app; avatar e barra de progresso são
  desenhados em cairo (a `ProgressBar` do tema crescia até 40 px antes do primeiro progresso).

## 4. Descoberta e pareamento

Reaproveitados sem mudança:

- **Descoberta:** mDNS na rede local e, fora dela, os aparelhos do Tailscale (`Engine` já monta a
  lista com a rota de cada um).
- **Pareamento:** o mesmo do app (código curto com compromisso, chaves estáticas e efêmeras,
  `docs/decisoes.md` §3). A gaveta **só lista aparelhos pareados**; para parear um novo, abre-se o
  RenanDrop. Parear exige olhar e digitar um código, o que não combina com um gesto de arrastar.
- Ordem na gaveta: on-line primeiro, depois por nome. Fora do ar aparece apagado e não aceita soltar.
  A legenda diz por onde vai: "Na rede local" ou "Pelo Tailscale".

## 5. Envio, progresso e confirmação

1. Soltar num cartão chama `send(peerIds, paths)`, o mesmo comando da janela principal; o envio
   entra na fila do `Engine` e aparece também na janela principal e na bandeja.
2. A gaveta escuta os eventos `rd` de transferência e mostra no cartão: "Confirme no <aparelho>",
   depois "60% · 5,4 MB/s" com barra, e no fim "Entregue ✓" (verde) ou o erro (vermelho).
3. **Confirmação no celular:** é a oferta (`offer`) do protocolo. Se o aparelho tiver
   `auto_accept` desligado, ele mostra "PC Casa quer enviar… Aceitar/Recusar" e a gaveta espera.
   O padrão atual é aceitar sozinho de aparelhos pareados (`core/src/store.rs`); a decisão de mudar
   esse padrão fica para o Renan (veja §8).
4. A gaveta fecha 2,5 s depois de tudo entregue (5 s em caso de erro). Fechar antes não cancela:
   o envio continua e segue visível na janela principal.
5. Retomada, faixas paralelas e segmentos de 8 MB são os do protocolo; nada muda.

## 6. Segurança

- **Nenhuma superfície de rede nova:** a gaveta não abre porta, não anuncia nada e não tem caminho
  próprio de envio. Tudo passa por `Engine::send`, com a mesma criptografia na rede local e no
  Tailscale.
- **Só aparelhos pareados** podem receber pela gaveta, e o receptor continua recusando no handshake
  quem não está pareado.
- **Soltar por engano:** o cartão só aceita depois de destacar ("Soltar para enviar"); aparelho fora
  do ar não aceita. Para quem quiser uma trava extra, o aparelho com `auto_accept` desligado pede
  confirmação.
- **Detecção local e passiva:** o X11 só informa que a seleção de arraste trocou de dono e onde está
  o ponteiro; o RenanDrop não lê o conteúdo do arraste até ele ser solto na gaveta. Em X11 qualquer
  programa já pode fazer isso, então não há permissão nova.
- No Windows, o gancho global de mouse só olha botão e posição, nunca teclado.

## 7. Limites conhecidos do protótipo

- **Memória:** medida parada, 75 s depois de abrir, somando PSS do app e dos filhos
  (`smaps_rollup`), build de depuração, Xvfb, mesmos argumentos:

  | | Memória parado | Processos | CPU parado (30 s) |
  |---|---|---|---|
  | WebView criado a cada arraste (1ª versão) | 16 MB | só o app | 0–10 ms |
  | WebView pré-carregado (2ª versão) | 99–118 MB | app + WebKitWebProcess + WebKitNetworkProcess | 50–60 ms |
  | **GTK nativo (agora)** | **26 MB** (16 MB depois de um envio) | só o app | 10 ms |
  | **Windows, Direct2D + acrílico** (runner do Actions, debug) | **36,4 MB** Working Set (9,6 MB privados) | só o app | não medido |

  Abre na hora (a borda→gaveta medida no roteiro inclui as pausas do `xdotool`) e fica dentro da
  meta de menos de 50 MB parado. Build de release não medido.
- Só X11. Em sessão Wayland a gaveta não liga.
- Vários monitores: usa o monitor do ponteiro no início do arraste. Os 314 px que ficam "fora da
  tela" podem aparecer no monitor vizinho à direita, se houver.
- O X só manda "entrou" quando o ponteiro **se mexe** depois de a faixa aparecer; parado em cima dela
  não abre.
- Pastas e vários itens seguem o `send` (que já percorre pastas, `core/src/fsx.rs`), mas o
  protótipo só foi testado com um arquivo; a legenda diz apenas "N itens".
- Aparelho Android: a tela de confirmação dele não foi testada (o "celular" dos prints é uma segunda
  instância do app no PC com esse nome).

## 8. Decisões tomadas sem o Renan (rever)

| Decisão | Por quê | Como mudar |
|---|---|---|
| Borda **direita** | É onde fica a bandeja/relógio na maioria dos layouts e longe do menu | Opção nas configurações (etapa 2) |
| Monitor do **ponteiro** | É para onde o usuário está olhando | Opção "sempre no monitor X" |
| Ligada por padrão no Linux X11, com `--no-edge` para desligar | Protótipo; a chave nas configurações vem na etapa 2 | Trocar por opção salva |
| Só aparelhos pareados | Parear exige código, não cabe num gesto | — |
| Gaveta em **GTK nativo**, criada uma vez (pedido do Renan: "padrão de mercado") | Abre na hora com 26 MB parado, contra ~100 MB do WebView | Portar para outro toolkit nativo por sistema (Win32/AppKit) nas etapas 4–5 |
| `auto_accept` **não** foi mudado | Mudar o padrão de todos é decisão de produto; nos testes o receptor estava com ele desligado | Decidir se a gaveta deve sempre pedir confirmação |

## 9. Plano em etapas

1. **Protótipo Linux X11** (este PR): detecção, faixa, gaveta, envio, progresso, confirmação.
2. **Configuração:** chave "Gaveta na borda" (ligada/desligada), lado (esquerda/direita), monitor;
   remover a dependência do `--no-edge`.
3. **Medir em máquina real** (Cinnamon com compositor, build de release): tempo até a faixa,
   memória durante e depois.
4. **Windows:** feito (gancho `WH_MOUSE_LL`, faixa em camadas e painel com acrílico do Windows 11 em
   Direct2D, abrindo em menos de 4 ms no runner); falta testar em Windows real com Explorer, Chrome e Outlook
   (anexos arrastados vêm como arquivo virtual `CFSTR_FILEDESCRIPTOR`, que precisa de tratamento).
5. **macOS:** `NSPanel` + monitor global; testar Finder, Safari e Mail.
6. **Wayland:** layer-shell para wlroots/KDE; avaliar extensão para GNOME.
7. **Android:** tela de confirmação com nome do PC, arquivo e tamanho, e notificação de progresso.
8. **Acabamento:** soltar em "todos", arrastar texto e links (não só arquivos), atalho de teclado
   para abrir a gaveta sem arrastar.

## 10. Provas (Linux, Xvfb + metacity, duas instâncias do app)

| | |
|---|---|
| ![faixa](features/borda-da-tela/prints/1-faixa-na-borda.png) | Arraste começou: faixa na borda |
| ![soltar](features/borda-da-tela/prints/2-gaveta-soltar.png) | Gaveta aberta, cartão destacado |
| ![confirmar](features/borda-da-tela/prints/3-confirmacao-no-aparelho.png) | Aparelho pede para aceitar; a gaveta espera |
| ![progresso](features/borda-da-tela/prints/4-progresso.png) | Progresso e velocidade no cartão |
| ![entregue](features/borda-da-tela/prints/5-entregue.png) | Entregue; a gaveta fecha sozinha |

Arquivo de 300 MB recebido com SHA-256 igual ao original (`5a5c2af421c558d6…`).

Depois da revisão de código o fluxo inteiro foi repetido (passar por cima, confirmar, progresso,
entregue) e um arraste curto, que termina antes de a página carregar, não deixa janela para trás:

![fluxo após a revisão](features/borda-da-tela/prints/6-fluxo-apos-revisao.png)

Com a gaveta pré-carregada (passar por cima, confirmar, progresso, entregue), sem espera na borda:

![gaveta pré-carregada](features/borda-da-tela/prints/7-pre-carregada.png)

O GIF [`arraste.gif`](features/borda-da-tela/prints/arraste.gif) mostra o arraste inteiro.

Memória (build de depuração, Xvfb, PSS somado do app e dos filhos, parado com
`--hidden`): 16 MB criando a gaveta a cada arraste, 99–118 MB com ela pré-carregada e 26 MB com a
gaveta GTK nativa (tabela na seção 7). O build de release não foi medido.

Gaveta em GTK nativo (faixa, gaveta destacada, confirmar no aparelho, progresso, entregue), mesmo
arquivo de 300 MB com SHA-256 igual (`5a5c2af421c558d6…`):

![gaveta GTK](features/borda-da-tela/prints/8-gtk-fluxo.png)

![tela inteira](features/borda-da-tela/prints/9-gtk-tela-inteira.png)

GIF da versão GTK: [`arraste-gtk.gif`](features/borda-da-tela/prints/arraste-gtk.gif).

Não provado: sessão real do Cinnamon com compositor, build de release, aparelho Android real,
Windows, macOS e Wayland.
