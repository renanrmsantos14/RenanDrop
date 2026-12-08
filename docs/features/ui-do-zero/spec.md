# Spec: UI do zero (PC e Android)

**Objetivo:** enviar um arquivo com um gesto: arrastar (PC) ou tocar (Android) no aparelho de destino. Tudo numa tela só, com visual nativo e discreto. Base: variação A "Aparelhos em destaque" (`prints/proto-A.png`).

## Estrutura (PC e Android)
- Cabeçalho: "RenanDrop", "● Visível como <nome> · porta <n>" (a porta fica), botão "Enviar…" (menu Arquivos / Pasta, para enviar sem arrastar) e engrenagem (Configurações).
- Grade de aparelhos: um cartão por aparelho pareado (ícone PC/celular, nome, estado "Pronto", "Fora da rede", "Enviando 42%"), depois os encontrados não pareados ("Toque para parear") e um cartão "Parear / adicionar por nome ou IP".
- "Recentes": uma lista com o que está em andamento no topo (barra, %, MB/s, Cancelar) e o histórico abaixo (Mostrar/Abrir). Substitui as abas Transferências e Histórico. "Limpar" fica à direita do título "Recentes", com confirmação ("Limpar o histórico e as transferências concluídas?").
- Pedidos (pareamento com código de 6 dígitos, aceitar envio) em modal, como hoje, no novo visual.
- Claro/escuro automático, cor de destaque única (azul), fonte do sistema. Versão `vX · dd/mm/aaaa HH:mm` no canto, sem capturar clique.

## Cortes aprovados
1. Sai o botão "Procurar de novo" (a busca é contínua; no Android, puxar para atualizar continua valendo).
2. Abas Transferências e Histórico viram a lista "Recentes".
3. A regra de aceite por aparelho (3 opções) vira um interruptor "Aceitar sem perguntar" no menu do aparelho. Ligado grava `true`; desligado grava `false`. Aparelho com `null` (herda a regra geral) mostra o valor efetivo.
- Ficam (não aprovados para corte): conexões paralelas nas Configurações e a porta no cabeçalho.

## Cenários de aceite (ação → resultado)
PC
1. Arrastar arquivo sobre o cartão de um pareado online → cartão destacado; soltar → envio começa só para ele e aparece em Recentes.
2. Soltar fora dos cartões → painel "Enviar para…" com os itens e os aparelhos selecionáveis → Enviar.
3. Clicar no cartão de pareado online → seletor de arquivos → envio para ele. Clique direito ou ⋯ → Enviar pasta, Renomear, Aceitar sem perguntar, Pode navegar nas pastas liberadas (com confirmação), Revogar pareamento (com confirmação).
4. `--send`/menu do Nemo com a janela aberta → painel "Enviar para…" com os itens.
5. Cartão de aparelho não pareado → Parear → modal com código → ambos viram pareados.
6. Pareado offline → cartão apagado, não aceita soltar nem clique de envio.
7. "Adicionar por nome ou IP" e "Remover da lista" (manual) continuam funcionando; aviso do Tailscale aparece embaixo da grade quando não está "ok".
8. Configurações: todas as opções de hoje (nome, pasta, tema, aceitar geral, notificações, iniciar com o sistema, Tailscale, atualizações automáticas, conexões paralelas, pastas liberadas, Atualizações, Encerrar). Clique fora, ✕ e Esc fecham; com alteração, "Descartar alterações?".
9. Ponto de aviso de atualização na engrenagem e popup de atualização continuam.

Android
10. Tocar num pareado online → seletor de arquivos → envio para ele; toque longo ou ⋯ → Enviar pasta, Pastas do PC (se tiver acesso), Renomear, Aceitar sem perguntar, Revogar.
11. Botão "Enviar arquivos" (flutuante) → seletor → folha "Enviar para…".
12. Compartilhar de outro app (`ShareActivity`) → folha "Enviar para…" no novo visual.
13. Pastas do PC (`BrowsePanel`), Ajustes, adicionar por IP, aviso de pedido pendente, pedir bateria sem restrição: todos no novo visual, mesmas funções.
14. Tema claro e escuro do sistema aplicados.

## Dependências do que muda
- PC: `app/ui/index.html`, `style.css`, `app.js` (reescritos); `common.js` e `splash.*` (popup de atualização) só recebem os tokens novos. `app/src/main.rs`: o evento `drag` passa a levar a posição (x, y) para saber o cartão sob o cursor. Comandos Tauri não mudam.
- Android: `MainActivity.kt`, `Ui.kt`, `Palette.kt`, `Components.kt`, `Rows.kt`, `SendPanel.kt`, `BrowsePanel.kt`, `ShareActivity.kt`. `Engine`, `Discovery`, `Notifier` e o módulo `protocol` não mudam.
- Fora de escopo: gaveta da borda (GTK/Direct2D nativa, `app/src/edge/`), protocolo, core Rust, notificações do Android, ícone do app.

## Irreversível
Nada. Só UI; config e dados dos perfis não mudam de formato.
