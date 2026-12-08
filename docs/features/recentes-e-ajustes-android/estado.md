# Recentes e Ajustes no Android

- Nível: 2 (duas telas, decisão de desenho, semeadura de histórico e prova nova no CI)
- Etapa: 6/7 Verificar
- Branch: t3/refaz-ui-recentes-ajustes-android
- Atualizado: 08/12/2026 11:16
- Go: 08/12/2026 11:03, Renan no card (5 tarefas, PR único para a main)

## Pedido
"refaça a UI que mostra os arquivos, para mostrar de forma mais intuitiva e refaça a questão dos ajustes UI". Só Android.

## Alinhado
- Recentes: nome não pode truncar cedo; falha com mensagem humana e "Tentar de novo"; sentido, tipo e dia legíveis; repetidos somados; FAB não cobre o último item.
- Ajustes: grupos, respiro entre interruptores, decidir se vale na hora ou mantém Salvar.
- Preservar: confirmação de reinício do serviço (nome, receber sem perguntar, conexões paralelas) com transferência ativa; alvos 48dp; claro e escuro; contentDescription.
- versionName conferido: Android tem versão própria (android/version.properties); sem defeito.

## Protótipo
Direções mostradas no chat em 08/12/2026 10:58.
- Recentes: A cartões em dois andares; B lista enxuta com um botão; C falha no topo e separação por sentido.
- Ajustes: A gaveta em grupos, vale na hora; B gaveta em grupos com Salvar; C tela cheia, vale na hora.
- Referências (Pablooo): Spark (grupos por data), Telefone iOS (repetidos somados e ação única à direita), XChat (grupos em cartões), Superlist (interruptor com descrição).
- Escolha (08/12/2026 11:02): Recentes A, Ajustes C, falha antiga com "Enviar de novo".

## Spec
spec.md, 5 tarefas.

## Construído (08/12/2026 11:16)
- Tarefa 1: `Recents.kt` (dia, repetidos, selo, frase de falha) com `RecentsTest`.
- Tarefa 2: cartão em dois andares, cabeçalhos de dia, "Detalhes", "Enviar de novo" (acha o aparelho pelo nome e abre a escolha de arquivos).
- Tarefa 3: Ajustes em tela cheia (`Overlay.page`), grava ao tocar; confirmação de reinício devolve o controle quando recusada; trocar o tema reabre os Ajustes no mesmo ponto.
- Tarefa 4: `--ez seed true` (só debug), `scripts/android-prints.sh` no smoke, skill `verificar-app-android`.
- Falta: CI verde, prints do emulador no PR, revisão.

## Pendências
- "Enviar de novo" pede os arquivos outra vez: o histórico não guarda o que foi enviado.
- Conexões paralelas: cada toque em − ou + reinicia o serviço (sem espera para juntar toques).

## Prints
- prints/antes-recentes.png, prints/antes-ajustes.png
