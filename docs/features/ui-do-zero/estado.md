# UI do zero (PC e Android)

- Nível: 2 (várias telas em duas plataformas, pedido aberto)
- Etapa: 5 de 7 Construir
- Próximo passo: tarefas 1–3 (PC) e 4–5 (Android) em paralelo · sozinho
- Branch e PR: t3/refazer-ui-do-zero · ainda não
- Protótipo: A · Aparelhos em destaque (`prints/proto-A.png`); B e C descartadas. Referências: LocalSend, Packet, Warp (Flathub)
- Go: 08/12/2026 08:48 por Renan (clique no card)
- PROD: ainda não
- Atualizado: 08/12/2026 08:48

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 08/12/2026 | PC (Tauri, `app/ui`) e Android (Kotlin Views) refeitos juntos, mesma linguagem visual | Pedido "do zero" nas duas pontas | Renan |
| 08/12/2026 | Recomeçar sem apego: visual genérico, fluxo de envio confuso e informação espalhada são problemas | Resposta do alinhamento | Renan |
| 08/12/2026 | Direção visual: nativo e discreto, claro/escuro automático, pouca cor | Resposta do alinhamento | Renan |
| 08/12/2026 | Pode cortar funções pouco usadas; Renan Code propõe os cortes na spec e o Renan confirma | Mensagem no alinhamento (substituiu "todas ficam") | Renan |
| 08/12/2026 | Protótipo A: aparelhos em destaque, arrastar até o aparelho, lista Recentes | Resolve fluxo confuso e informação espalhada | Renan |
| 08/12/2026 | Cortes aprovados: botão Procurar de novo, abas Transferências/Histórico (viram Recentes), aceite por aparelho vira interruptor | Card de cortes | Renan |
| 08/12/2026 | Ficam: conexões paralelas nas Configurações e porta no cabeçalho | Cortes 4 e 5 não aprovados | Renan |

## Antes
- PC: `docs/features/app-completo/prints/` (1 a 17) e `docs/features/borda-da-tela/prints/`; Android: `docs/features/puxar-do-pc/prints/`.
- PC hoje: cabeçalho com nome e porta, zona de soltar sempre visível, cartão "itens prontos" com checkboxes de aparelho, abas Aparelhos / Transferências / Histórico, adicionar por nome ou IP inline, Configurações em gaveta.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | PC: base visual e tela principal (cabeçalho, grade de aparelhos, Recentes, menu do aparelho) em `app/ui/*` | - | 1, 3, 5, 6, 7 | Duas instâncias sob Xvfb (verificar-app-pc 2–3), prints claro e escuro | Sonnet | pendente |
| 2 | PC: arrastar até o cartão (posição no evento `drag` em `main.rs`) e painel "Enviar para…" (soltar fora, `--send`) | 1 | 1, 2, 4 | Xvfb: arraste real com xdotool, hash igual no destino (verificar-app-pc 4) | Sonnet | pendente |
| 3 | PC: Configurações, modais (código, aceite, descartar) e popup de atualização no novo visual | 1 | 8, 9 | verificar-app-pc 5, 9, 10; prints | Sonnet | pendente |
| 4 | Android: tokens (`Palette`, `Ui`, `Components`), tela principal com grade, Recentes e botão Enviar | - | 10, 11, 14 | `assembleDebug lintDebug testDebugUnitTest`; prints no emulador se houver RAM, senão não provado | Sonnet | pendente |
| 5 | Android: folha Enviar para (SendPanel/ShareActivity), Pastas do PC, Ajustes e diálogos | 4 | 12, 13 | idem 4; interoperabilidade `:protocol:test` | Sonnet | pendente |
| 6 | Revisão (code-review Opus com a spec), qualidade, verificar-app-pc/android atualizadas, ux-audit Fluxo | 1–5 | todos | tabela de cenários marcada | Opus | pendente |

## Pendências e fora de escopo
- Protocolo, core em Rust e motor de transferência ficam como estão (só UI).

## Retro
-
