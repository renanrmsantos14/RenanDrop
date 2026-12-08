# UI do zero (PC e Android)

- Nível: 2 (várias telas em duas plataformas, pedido aberto)
- Etapa: 7 de 7 Entregar
- Próximo passo: merge do PR #20 com CI verde (ok do Renan em 08/12/2026) · sozinho
- Branch e PR: t3/refazer-ui-do-zero · https://github.com/renanrmsantos14/RenanDrop/pull/20
- Protótipo: A · Aparelhos em destaque (`prints/proto-A.png`); B e C descartadas. Referências: LocalSend, Packet, Warp (Flathub)
- Go: 08/12/2026 08:48 por Renan (clique no card)
- PROD: ainda não
- Atualizado: 08/12/2026 09:50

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
| 08/12/2026 | Tela principal: direção "Radar central" (vazia com ilustração + 1 botão; porta e Tailscale em etiquetas; Recentes só com itens; pasta só nos Ajustes), no Android e no PC | Print do emulador: excesso de subtítulos, pouco elemento, desorganizado | Renan |
| 08/12/2026 | Ícone novo: avião de papel branco sobre #2563EB (proposta C de 4), PC e Android | Ícone antigo não combinava com a UI nova | Renan |

## Antes
- PC: `docs/features/app-completo/prints/` (1 a 17) e `docs/features/borda-da-tela/prints/`; Android: `docs/features/puxar-do-pc/prints/`.
- PC hoje: cabeçalho com nome e porta, zona de soltar sempre visível, cartão "itens prontos" com checkboxes de aparelho, abas Aparelhos / Transferências / Histórico, adicionar por nome ou IP inline, Configurações em gaveta.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | PC: base visual e tela principal (cabeçalho, grade de aparelhos, Recentes, menu do aparelho) em `app/ui/*` | - | 1, 3, 5, 6, 7 | Duas instâncias sob Xvfb (verificar-app-pc 2–3), prints claro e escuro | Sonnet | feito · prints mock (`depois-pc-*`) |
| 2 | PC: arrastar até o cartão (posição no evento `drag` em `main.rs`) e painel "Enviar para…" (soltar fora, `--send`) | 1 | 1, 2, 4 | Xvfb: arraste real com xdotool, hash igual no destino (verificar-app-pc 4) | Sonnet | feito · drag no mock ok; `main.rs` aguarda CI; arraste real não provado |
| 3 | PC: Configurações, modais (código, aceite, descartar) e popup de atualização no novo visual | 1 | 8, 9 | verificar-app-pc 5, 9, 10; prints | Sonnet | feito · prints mock |
| 4 | Android: tokens (`Palette`, `Ui`, `Components`), tela principal com grade, Recentes e botão Enviar | - | 10, 11, 14 | `assembleDebug lintDebug testDebugUnitTest`; prints no emulador se houver RAM, senão não provado | Sonnet | feito · compile/lint/testes locais ok; prints no CI |
| 5 | Android: folha Enviar para (SendPanel/ShareActivity), Pastas do PC, Ajustes e diálogos | 4 | 12, 13 | idem 4; interoperabilidade `:protocol:test` | Sonnet | feito · idem 4 |
| 6 | Revisão (code-review Opus com a spec), qualidade, verificar-app-pc/android atualizadas, ux-audit Fluxo | 1–5 | todos | tabela de cenários marcada | Opus | feito · revisão Opus (17 achados corrigidos), qualidade 2 passadas (a315ccc), skills de verificação atualizadas |

## Cenários
| # | Resultado |
|---|---|
| 1, 2 | passou (mock: destaque do cartão e painel Enviar para…); arraste real Linux/Windows não provado |
| 3, 5, 6, 7 | passou (mock, prints); fluxo com duas instâncias (Xvfb) não provado |
| 4 | não provado (`--send` real) |
| 8, 9 | passou (mock: Configurações, descartar, popup) |
| 10–13 | tela principal renderiza no emulador (API 34 e 35); toque, folha Enviar para e TalkBack não provados |
| 14 | passou (emulador API 35, tela Radar claro e escuro no CI 1c3e14b) |
| Segurança | sem superfície nova: textContent em todo dado de par, innerHTML só com ícones constantes, confirmações preservadas |

## Pendências e fora de escopo
- Protocolo, core em Rust e motor de transferência ficam como estão (só UI).

- Ícone PC/celular: o protocolo não informa o tipo; PC usa sempre notebook, Android adivinha pelo nome.
- Android: "Pastas do PC" só aparece com o aparelho online.
- Cartão de atualização em uma linha não foi visto no emulador (no último print não havia versão nova).
- Baixa (revisão): no PC, mouse solto fora da janela deixa `held` true até o próximo mouseup e adia o redesenho.
- Mock do PC (`scripts/ui-mock/index.html`) duplica a estrutura de `app/ui/index.html`: mudou um, mude o outro.

## Retro
- Funcionou: mock em `scripts/ui-mock` + Chromium `--headless=old` deu prints do PC sem compilar; revisão Opus pegou a escala do drag no Linux antes do PR.
- Travou: PR em conflito com a `main` (#19) não dispara o android-smoke; o primeiro print do emulador saiu coberto pelo diálogo de notificação (corrigido no workflow).
- Próxima vez: mesclar a `main` antes de abrir o PR; prova de arraste real precisa de Xvfb com duas instâncias, que ainda não existe no CI.
