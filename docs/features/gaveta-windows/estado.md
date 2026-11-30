# Gaveta da borda no Windows

- Nível: 2 (plataforma nova, Win32/OLE, teste em outra máquina)
- Etapa: 7 de 7 Entregue (merge pedido por Renan em 30/11/2026 13:14)
- Próximo passo: teste no Windows real quando houver (desfoque, tema escuro, escala, dois monitores) · com você
- Branch e PR: feat/gaveta-windows · https://github.com/renanrmsantos14/RenanDrop/pull/14
- Protótipo: variação B "Windows 11 puro" (rodada 2; Design da thread)
- Go: 30/11/2026 10:17 por Renan (card); rodada 2: 30/11/2026 12:05 por Renan (card)
- PROD: ainda não
- Atualizado: 30/11/2026 13:14

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 30/11/2026 | Detecção por gancho de mouse (`WH_MOUSE_LL`) | Barato, igual ao Linux, sem janela permanente | Renan |
| 30/11/2026 | Só arquivos reais (Explorer); anexo do Outlook depois | Arquivo virtual exige gravar temporário | Renan |
| 30/11/2026 | Não usar o notebook Betinhos-Renan; prova no runner Windows do Actions | Pedido do Renan | Renan |
| 30/11/2026 | Desenho em Direct2D/DirectWrite + `UpdateLayeredWindow`, sem WebView | Padrão de overlay nativo no Windows; mesma linha da gaveta GTK | Claude (assumido) |
| 30/11/2026 | Segurança: revisado, 2 achados corrigidos (log filtrado; demais informativos) | Revisão adversarial da gaveta Windows | Claude |
| 30/11/2026 | Visual "Windows 11 puro" (variação B): acrílico do sistema (DWM), cantos e sombra do sistema, Segoe UI Variable, cor de destaque do usuário, tema claro/escuro; Win10 cai para sólido | Pedido: "extremamente rápido e integrado no sistema" | Renan (card) |
| 30/11/2026 | Abre deslizando 120 ms, começando no mesmo quadro | Sensação de painel do sistema sem atrasar | Renan (card) |
| 30/11/2026 | Linux fica como está nesta rodada | Pedido do Renan | Renan (card) |
| 30/11/2026 | Meta de velocidade: faixa e 1º quadro da gaveta ≤ 16 ms após o gatilho, medido e registrado no CI | Tornar "extremamente rápido" verificável | Claude (assumido) |

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | Lógica compartilhada (`edge/common.rs`) + gaveta Windows (`edge/win.rs`): gancho, janela, `IDropTarget`, desenho, estados | — | 1–4 e 6 | `cargo check --target x86_64-pc-windows-msvc`, clippy; CI Linux verde (cenário 5) | Opus | passou (check cruzado: clippy Windows e Linux, fmt, 13 testes; não rodou em Windows real) |
| 2 | Teste ponta a ponta no runner Windows: ajudante que faz `DoDragDrop` real de um arquivo com `SendInput`, receptor CLI pareado, prints e SHA-256 | 1 | 1–4, 6 | job `windows-e2e` verde, prints como artefato | Sonnet | feito: run verde https://github.com/renanrmsantos14/RenanDrop/actions/runs/46440775057 (arraste OLE real no runner `windows-latest`, 1024x768; faixa, gaveta, "Confirme no Celular do Renan", progresso, "Entregue ✓"; 200 MB com SHA-256 igual; soltar fora = DROPEFFECT_NONE e nada recebido; parado: Working Set 30,9 MB, Private 5,6 MB; prints em `prints/`) |
| 3 | Doc (`docs/borda-da-tela.md`, seções Windows, 7, 9, 10) e prints no PR | 2 | — | revisão | Sonnet | passou |
| 4 | Visual integrado no Windows (acrílico DWM, cor de destaque, Segoe, ícones Fluent, painel flutuante fora da barra de tarefas, deslizar 120 ms) + medição de tempo no e2e | 3 | gaveta com visual B; tempos ≤ 16 ms | prints do CI + tempos no `resultado.json` | Opus | feito: run verde https://github.com/renanrmsantos14/RenanDrop/actions/runs/46450332568 (SHA d6d589a; 15 checks ok; 200 MB com SHA-256 igual; "fora" sem drop). Tempos (QPC, build debug, runner sem GPU): faixa_ms 0,63 e 0,68; gaveta_ms 3,41 e 2,81 (meta ≤ 16). DWM aceitou o acrílico (log "fundo acrílico do sistema"), mas o runner desenha a cor de reserva opaca: o desfoque não foi visto. Fontes Segoe UI Variable Text e Segoe Fluent Icons. Parado: Working Set 36,4 MB, Private 9,6 MB. Prints em `docs/features/gaveta-windows/prints/` |

## Ações críticas (só nível 3)
| # | Ação | Alvo real (ambiente, tabela, registros) | Simulação | Backup conferido | Plano de volta | Executada em |
|---|---|---|---|---|---|---|

## Pendências e fora de escopo
- Arquivo virtual (Outlook), macOS, Wayland, configuração de lado/monitor.
- Prova em Windows real (notebook) fica com o Renan: escala 125–150%, dois monitores, Explorer real, release.
- Cenário 4 (arraste de janela/texto) não automatizado.
- Não provado: desfoque do acrílico (o runner mostra a cor de reserva), Windows 10 (fundo sólido), modo escuro, cor de destaque diferente do azul padrão, escala ≠ 100% e tempos em build de release.

## Retro
- `cargo check` cruzado para Windows funcionou com um `llvm-rc` falso no PATH (o `tauri-winres` exige): evitou esperar o CI a cada ajuste.
- O runner `windows-latest` tem desktop interativo: `DoDragDrop` real + `SendInput` provou o fluxo sem o notebook.
- Retrabalho: o e2e esperava log de `Drop` no cenário "fora", mas o OLE nem chama `Drop` quando `DragOver` devolve NONE.
- Teste intermitente `relancar_filtra_os_argumentos` ("Text file busy") apareceu uma vez no CI, fora do código tocado.
- Rodada 2: `cargo clippy --examples` cruzado só checa os exemplos, não o binário; use `--bins --examples` (o primeiro clippy "limpo" escondia 2 erros).
- Rodada 2: o print 5-entregue saía antes do emissor saber do fim; o e2e agora espera o log "envio terminou".
- Rodada 2: `KillTimer` não tira da fila um `WM_TIMER` já postado; o tique atrasado do deslizar reabria o painel fechado (pego na revisão Opus).
- Runner sem GPU aceita o backdrop DWM mas pinta a cor de reserva: o desfoque só se prova em Windows real.
