# Unificar RenanClip no RenanDrop

- Nível: 3 (migra o histórico real do RenanClip e muda quem recebe a área de transferência)
- Etapa: 3 de 7 Spec e plano
- Próximo passo: spec, plano e revisão adversarial · sozinho
- Branch e PR: feat/unificar-renanclip · ainda não
- Protótipo: C, lista única com filtro (Tudo, Copiados, Arquivos)
- Go: pendente
- PROD: ainda não
- Atualizado: 11/12/2026 10:12

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 11/12/2026 | Unir RenanClip e RenanDrop num app só, sem mudar as funções; RenanMeet e RenanTalk ficam fora | Mesmo pareamento, bandeja, serviço e atualizador em dobro | Renan |
| 11/12/2026 | Nome do app: RenanDrop | Mantém nome, ícone e autoupdate | Renan |
| 11/12/2026 | Área de transferência ligada em todos os aparelhos já pareados no RenanDrop, com chave por aparelho para desligar | Funcionar sem configurar; risco (tudo que se copia vai a todos) apresentado e aceito | Renan |
| 11/12/2026 | Provado o app novo, o RenanClip antigo é encerrado e sai do início automático no PC; histórico e repositório ficam | Caminho de volta | Renan |

## Levantamento
- O RenanDrop já tem sessão cifrada entre pareados, descoberta, endereço e tailnet. A área de transferência entra como um canal dessa sessão; some a segunda porta e o segundo pareamento.
- Quadro cifrado do RenanDrop tem teto (`MAX_PLAIN`); texto copiado vai até 1 MB, então texto grande vai em blocos.
- `panic = "abort"`: um panic na área de transferência derruba o app inteiro; o código novo não usa `unwrap` em caminho de rede ou disco.
- No máximo 64 conexões de entrada; o canal é um por aparelho.
- No Android os applicationId são diferentes: não lê o histórico antigo.
- O RenanClip antigo não tem comando de sair; por isso o PID que segura a trava.
- Merge na main publica e os aparelhos se atualizam sozinhos.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | Núcleo Rust: `core/src/clip/{store,proto,engine}.rs`, canal em `engine.rs`, espera progressiva, `docs/protocolo.md` (Opus) | - | 1, 3, 4, 7, 10 | testes com dois motores: entrega, não pareado, desligado com fila, desfazer par, eco, versão antiga; CI | 3 | |
| 2 | Protocolo Android: canal em `Node.kt`, `Clip.kt` (Opus) | 1 | 1, 3, 4 | teste de interoperabilidade Kotlin com `renandrop-cli`; CI | 3 | |
| 3 | PC: captura, aplicar, OCR, atalho, lista rápida, pausa (`app/src/clip/*`) (Sonnet) | 1 | 1, 6, 7 | CI: Linux com Xvfb e Windows com dois perfis, copiar em A e ler em B | 3 | |
| 4 | PC: lista única, filtros, busca, chave por aparelho, ajustes; `DESIGN.md` (Sonnet) (tela: ui-ux-pro-max, emil-design-eng) | 3 | 3, 5, 7 | prints no CI, `ux-audit` Fluxo | 3 | |
| 5 | Android: SQLite, serviço único, bloco, dois alvos de compartilhar (Sonnet) | 2 | 2, 3, 7 | testes JVM e `android-smoke` | 3 | |
| 6 | Android: lista única, filtros, chave por aparelho, ajustes (Sonnet) (tela: ui-ux-pro-max, emil-design-eng) | 5 | 3, 5 | prints do emulador no CI | 3 | |
| 7 | PC: trazer histórico e encerrar o antigo (Opus) | 3, 4 | 8, 9 | CI Windows e Linux com RenanClip real v0.0.16 e banco de teste: contagem, hash do original, repetir, falha no meio, volta | 3 | |
| 8 | Revisão adversarial do diff, skills `verificar-*`, docs, PR para a main (Opus) | 1 a 7 | todos | revisão sem achado válido, CI verde | 3 | |
| 9 | Crítica A: publicar | 8 | 10 | ver ações críticas | 4 | |
| 10 | Crítica B: trazer histórico no notebook | 9 | 1, 8, 9 | ver ações críticas | 4 | |

## Ações críticas (só nível 3)
| # | Ação | Alvo real (ambiente, tabela, registros) | Simulação | Backup conferido | Plano de volta | Executada em |
|---|---|---|---|---|---|---|
| A | Merge na `main` (publica; aparelhos atualizam e a área de transferência liga) | release do RenanDrop para PC e Android; aparelhos pareados (contar no notebook antes do card) | CI com os binários do PR, inclusive contra a v0.0.19 | tag v0.0.19 e seus arquivos no release | reverter o PR e publicar versão nova; o que já foi enviado não volta | |
| B | Clicar em "Trazer histórico e encerrar o RenanClip" | notebook Windows, `%APPDATA%\RenanClip\renanclip.db` (contar itens e fixados antes do card) | tarefa 7, em cópia | o próprio original, só lido; hash antes e depois | abrir o `renanclip.exe` antigo; valor do início automático guardado em arquivo | |

## Pendências e fora de escopo
- O checkout local ~/Desktop/Projetos/RenanClip está com 97 alterações não commitadas (quase tudo exclusão) e 49 commits atrás: não mexer. A fonte é `origin/main`.
- Referências de design (3 a 6) antes da tarefa 4.

## Retro
-
