# Gaveta na borda da tela

Arrastar qualquer arquivo (do gerenciador de arquivos, do navegador, de qualquer programa) até a
borda direita da tela abre uma gaveta com os aparelhos pareados. Soltar em cima de um envia na hora,
com progresso na gaveta e confirmação no aparelho.

Estado: **protótipo funcionando no Linux X11** (`app/src/edge.rs`, `app/ui/edge.*`). Windows, macOS
e Wayland estão descritos aqui, mas não foram implementados.

![Arraste até a borda, soltar no celular, confirmar e entregar](features/borda-da-tela/prints/arraste.gif)

## 1. Como funciona, em uma frase por peça

| Peça | O que faz | Onde |
|---|---|---|
| Detector | Percebe que *algum* programa começou um arraste, sem varrer nada enquanto ninguém arrasta | `edge.rs`, `mod x11` |
| Faixa | Janela de 6 px na borda direita do monitor onde está o ponteiro, sempre por cima | `edge.rs::build` |
| Gaveta | A mesma janela, deslizada para dentro (320 px), com os aparelhos pareados | `ui/edge.js` |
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

### Windows (não implementado)

- **Janela:** `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE` (não aparece na barra de
  tarefas, fica por cima, não rouba o foco) e `RegisterDragDrop` com um `IDropTarget` (OLE). O Tauri
  já registra o `IDropTarget` do WebView2, então a parte de soltar vem pronta.
- **Detecção do início:** o Windows não publica "começou um arraste" para terceiros. Opções:
  1. gancho de mouse de baixo nível (`SetWindowsHookEx(WH_MOUSE_LL)`) que marca botão pressionado e
     deslocamento maior que `SM_CXDRAG`; com o botão ainda pressionado, mostra a faixa quando o
     ponteiro passa a ~40 px da borda. Simples e barato, mas também dispara em seleção de texto e
     arraste de janela; a faixa some sozinha se nada entrar nela.
  2. faixa de 1–2 px sempre presente, transparente e sem clique fora do arraste
     (`WS_EX_TRANSPARENT` até chegar um `DragEnter`). Não depende de gancho, mas a janela existe o
     tempo todo.
  Recomendação: começar pela opção 1, sem WebView até a faixa ser necessária, igual ao Linux.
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

- **Pré-carregada:** criada escondida quando o app abre, com a página já carregando; o arraste só a
  mostra e o fim do arraste (ou do envio) só a esconde. Abre na hora, mas custa memória com o app
  parado (seção 7). Se a pré-carga falhar, o arraste cria a janela na hora, como antes.
- Tipo `Dock` no GTK (`set_type_hint`): o gerenciador de janelas a mantém por cima, sem borda, sem
  barra de tarefas e sem roubar o foco do programa de onde o arraste saiu.
- Sempre com **320 px de largura**: recolhida, só os primeiros 6 px ficam dentro da tela; aberta,
  a janela inteira desliza para dentro. Abrir **move**, não redimensiona, porque redimensionar no meio
  de um arraste faz o X mandar um "saiu" falso seguido de "entrou", e a gaveta piscava.
- Fica na borda direita do monitor onde está o ponteiro, na altura toda dele.
- Ao "entrar", o próprio Rust já abre a gaveta e guarda os caminhos: na primeira vez a página pode
  ainda estar carregando, e sem isso o ponteiro saía da faixa de 6 px antes de ela reagir. A página
  só lê esse estado (`edge_state`) depois de registrar os avisos, para nenhum cair no intervalo; se
  o arraste acabar antes de ela carregar (logo depois de abrir o app), o Rust esconde a janela.
- Como a página não recarrega, ela zera o próprio estado (envios, caminhos, destaque) ao esconder e
  relê aparelhos e tema a cada arraste novo.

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

- **Memória da pré-carga (o preço de abrir na hora):** com a janela criada a cada arraste, a página
  levava ~4,8 s para carregar com a máquina folgada e 6–20 s com ela carregada (Xvfb, build de
  depuração). Pré-carregada, abre assim que o ponteiro chega na borda. Medido parado, 75 s depois de
  abrir, somando PSS do app e dos filhos (`smaps_rollup`), mesma máquina e mesmos argumentos:

  | | Memória parado | Processos | CPU parado (30 s) |
  |---|---|---|---|
  | Criar a cada arraste (antes) | 16 MB | só o app | 0–10 ms |
  | Pré-carregada (agora) | 99–118 MB | app + WebKitWebProcess + WebKitNetworkProcess | 50–60 ms |

  São **+85 a +100 MB** parado e CPU desprezível (~0,2% de um núcleo). Isso estoura a meta de menos de
  50 MB parado. Build de release não medido; o grosso é o WebKit, que é o mesmo nos dois builds.
  Saídas se o custo pesar: pré-carregar só depois do primeiro arraste, descarregar após N minutos sem
  uso, ou desenhar a faixa e a gaveta em GTK puro (sem WebView, poucos MB).
- Logo depois de abrir o app a página ainda está carregando; um arraste nesse intervalo mostra a
  faixa vazia e o Rust a esconde ao soltar.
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
| Gaveta **pré-carregada** (pedido do Renan) | Abrir na hora vale mais que ~100 MB parado | Voltar a criar por arraste ou pré-carregar após o 1º uso |
| `auto_accept` **não** foi mudado | Mudar o padrão de todos é decisão de produto; nos testes o receptor estava com ele desligado | Decidir se a gaveta deve sempre pedir confirmação |

## 9. Plano em etapas

1. **Protótipo Linux X11** (este PR): detecção, faixa, gaveta, envio, progresso, confirmação.
2. **Configuração:** chave "Gaveta na borda" (ligada/desligada), lado (esquerda/direita), monitor;
   remover a dependência do `--no-edge`.
3. **Medir em máquina real** (Cinnamon com compositor, build de release): tempo até a faixa,
   memória durante e depois. Se o primeiro arraste ainda falhar, aquecer o WebView só no primeiro
   arraste (já é o caso) ou deixar a faixa nativa GTK sem WebView até "entrar".
4. **Windows:** gancho `WH_MOUSE_LL` + janela tool/topmost; testar com Explorer, Chrome e Outlook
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

Memória (build de depuração, Xvfb, PSS somado do app e dos filhos do WebKit, parado com
`--hidden`): 16 MB criando a gaveta a cada arraste e 99–118 MB com ela pré-carregada (tabela na
seção 7). O build de release não foi medido.

Não provado: sessão real do Cinnamon com compositor, build de release, aparelho Android real,
Windows, macOS e Wayland.
