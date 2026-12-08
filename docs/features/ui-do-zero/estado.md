# UI do zero (PC e Android)

- Nível: 2 (várias telas em duas plataformas, pedido aberto)
- Etapa: 2 de 7 Protótipo
- Próximo passo: referências visuais e 3 variações lado a lado · sozinho, depois escolha com você
- Branch e PR: t3/refazer-ui-do-zero · ainda não
- Protótipo: pendente
- Go: pendente
- PROD: ainda não
- Atualizado: 08/12/2026 08:42

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 08/12/2026 | PC (Tauri, `app/ui`) e Android (Kotlin Views) refeitos juntos, mesma linguagem visual | Pedido "do zero" nas duas pontas | Renan |
| 08/12/2026 | Recomeçar sem apego: visual genérico, fluxo de envio confuso e informação espalhada são problemas | Resposta do alinhamento | Renan |
| 08/12/2026 | Direção visual: nativo e discreto, claro/escuro automático, pouca cor | Resposta do alinhamento | Renan |
| 08/12/2026 | Pode cortar funções pouco usadas; Renan Code propõe os cortes na spec e o Renan confirma | Mensagem no alinhamento (substituiu "todas ficam") | Renan |

## Antes
- PC: `docs/features/app-completo/prints/` (1 a 17) e `docs/features/borda-da-tela/prints/`; Android: `docs/features/puxar-do-pc/prints/`.
- PC hoje: cabeçalho com nome e porta, zona de soltar sempre visível, cartão "itens prontos" com checkboxes de aparelho, abas Aparelhos / Transferências / Histórico, adicionar por nome ou IP inline, Configurações em gaveta.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|

## Pendências e fora de escopo
- Protocolo, core em Rust e motor de transferência ficam como estão (só UI).

## Retro
-
