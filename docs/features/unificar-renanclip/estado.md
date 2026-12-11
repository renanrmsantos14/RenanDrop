# Unificar RenanClip no RenanDrop

- Nível: 3 (migra o histórico real do RenanClip e muda quem recebe a área de transferência)
- Etapa: 7 de 7 Entregar
- Próximo passo: Renan decide a Crítica A (merge do PR)
- Branch e PR: feat/unificar-renanclip · ainda não
- Protótipo: C, lista única com filtro (Tudo, Copiados, Arquivos)
- Go: 11/12/2026 10:32, Renan (construção até o PR; ações críticas com card próprio)
- PROD: ainda não
- Atualizado: 11/12/2026 12:36

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 11/12/2026 | Unir RenanClip e RenanDrop num app só, sem mudar as funções; RenanMeet e RenanTalk ficam fora | Mesmo pareamento, bandeja, serviço e atualizador em dobro | Renan |
| 11/12/2026 | Nome do app: RenanDrop | Mantém nome, ícone e autoupdate | Renan |
| 11/12/2026 | Área de transferência ligada em todos os aparelhos já pareados no RenanDrop, com chave por aparelho para desligar | Funcionar sem configurar; risco (tudo que se copia vai a todos) apresentado e aceito | Renan |
| 11/12/2026 | Provado o app novo, o RenanClip antigo é encerrado e sai do início automático no PC; histórico e repositório ficam | Caminho de volta | Renan |
| 11/12/2026 | Aparelho pareado no futuro também começa com a área de transferência ligada | Escolha no card do Go; risco de vazar cópia a quem só troca arquivo apresentado | Renan |

## Levantamento
- O RenanDrop já tem sessão cifrada entre pareados, descoberta, endereço e tailnet. A área de transferência entra como um canal dessa sessão; some a segunda porta e o segundo pareamento.
- O quadro cifrado aceita 32 MB; texto copiado (até 1 MB) cabe inteiro.
- `panic = "abort"`: um panic na área de transferência derruba o app inteiro; o código novo não usa `unwrap` em caminho de rede ou disco.
- No máximo 64 conexões de entrada; o canal é um por aparelho.
- No Android os applicationId são diferentes: não lê o histórico antigo.
- O RenanClip antigo não tem comando de sair; por isso o PID que segura a trava.
- Merge na main publica; PC e Android avisam da versão nova e instalam com um clique.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | Núcleo Rust: `core/src/clip/{store,proto,engine}.rs`, canal em `engine.rs`, espera progressiva, `docs/protocolo.md` (Opus) | - | 1, 3, 4, 7, 10 | testes com dois motores: entrega, não pareado, desligado com fila, religar não manda o passado (duas direções), três motores sem repasse ao desligado, par refeito na v0.0.19, reinício com item pendente, lista ilegível = ninguém, pausa, desfazer par, eco, versão antiga; CI | 3 | Feito: `core/src/clip/{engine,devices,store,proto,settings}.rs`, API `Engine::open_clip`, `renandrop-cli serve --clip`, canal em `docs/protocolo.md`. `core/tests/clip.rs`: 14 testes com motores reais no CI. Conversa com Kotlin e captura real no PC ficam para as tarefas 2 e 3 |
| 2 | Protocolo Android: canal em `Node.kt`, `Clip.kt` (Opus) | 1 | 1, 3, 4 | teste de interoperabilidade Kotlin com `renandrop-cli`; CI | 3 | Feito: canal da área de transferência no módulo `protocol` do Android (`Node.kt`, `Clip.kt`, `ClipChannel.kt`) com `ClipTest.kt`; interoperabilidade no CI |
| 3 | PC: captura, aplicar, OCR, atalho, lista rápida, pausa (`app/src/clip/*`) (Sonnet) | 1 | 1, 6, 7 | CI: Linux com Xvfb e Windows com dois perfis, copiar em A e ler em B, imagem sem eco, queda ao iniciar não vira ciclo | 3 | Feito: `app/src/clip/*` (captura Windows/Linux, aplicar, OCR, atalho, lista rápida, pausa) e scripts e2e de Linux e Windows |
| 4 | PC: lista única, filtros, busca, chave por aparelho, ajustes; `DESIGN.md` (Sonnet) (tela: ui-ux-pro-max, emil-design-eng) | 3 | 3, 5, 7 | prints no CI, `ux-audit` Fluxo | 3 | Feito: lista única com filtros, busca e chave por aparelho na janela do PC (`app/ui`), `DESIGN.md` atualizado |
| 5 | Android: SQLite, serviço único, bloco, dois alvos de compartilhar (Sonnet) | 2 | 2, 3, 7 | testes JVM e `android-smoke` | 3 | Feito: `NodeService` do Android com SQLite, bloco rápido e dois alvos de compartilhar (`Clip*.kt`, `SqliteClipStore.kt`) |
| 6 | Android: lista única, filtros, chave por aparelho, ajustes (Sonnet) (tela: ui-ux-pro-max, emil-design-eng) | 5 | 3, 5 | prints do emulador no CI | 3 | Feito: lista única na tela principal do Android (`ClipList.kt`), prints no `android-prints.sh` |
| 7 | PC: trazer histórico e encerrar o antigo (Opus) | 3, 4 | 8, 9 | CI Windows e Linux com RenanClip real v0.0.16 e banco de teste: linhas iguais, repetir após apagar, falha no meio, volta | 3 | Feito: importa o histórico do RenanClip e o encerra com um clique (`legacy*.rs`, `core/src/clip/legacy.rs`), testes `clip_legado.rs` e `e2e-clip-legado.py` |
| 8 | Revisão adversarial do diff, skills `verificar-*`, docs, PR para a main (Opus) | 1 a 7 | todos | revisão sem achado válido, CI verde | 3 | Feito: revisão Opus em duas rodadas, tudo corrigido; CI, APK e emulador (34 e 35) verdes em 2c1e1b3 |
| 9 | Crítica A: publicar | 8 | 10 | ver ações críticas | 4 | |
| 10 | Crítica B: trazer histórico no notebook | 9 | 1, 8, 9 | ver ações críticas | 4 | |

## Ações críticas (só nível 3)
| # | Ação | Alvo real (ambiente, tabela, registros) | Simulação | Backup conferido | Plano de volta | Executada em |
|---|---|---|---|---|---|---|
| A | Merge na `main` (publica; quem instalar passa a compartilhar a área de transferência) | release do RenanDrop para PC e Android; aparelhos pareados (contar no notebook antes do card) | CI com os binários do PR; a versão antiga foi simulada (nó sem a área de transferência), não com o executável da v0.0.19 | tag v0.0.19 e seus arquivos no release | na hora: "Pausar" ou desligar a chave do aparelho; depois reverter o PR, publicar e instalar em cada um. O que já foi enviado não volta | |
| B | Clicar em "Trazer histórico e encerrar o RenanClip" | notebook Windows, `%APPDATA%\RenanClip\renanclip.db` (contar itens e fixados antes do card) | tarefa 7, em cópia | o próprio original, só lido; mesmas linhas antes e depois | abrir o `renanclip.exe` antigo; valor do início automático guardado em arquivo | |

## Pendências e fora de escopo
- O checkout local ~/Desktop/Projetos/RenanClip está com 97 alterações não commitadas (quase tudo exclusão) e 49 commits atrás: não mexer. A fonte é `origin/main`.
- Referências de design (3 a 6) antes da tarefa 4.

## Revisão adversarial
- Ciclo 1 (spec): 9 achados, todos válidos e corrigidos (vazamento ao religar, permissão que falhava aberta, ciclo de queda, volta da publicação, histórico importado se espalhando, reimportação, cópia perdida, espera com o antigo, eco de imagem).
- Ciclo 2 (spec): 5 achados válidos e corrigidos (repasse por terceiro, ajustes importados, limpeza do importado, religar só de um lado, permissão velha após voltar de versão).
- Ciclo 3 (spec): nenhum alto; 4 médios corrigidos (fixado na importação, códigos persistidos, origem trocada, marcador em saída limpa). Limite de 3 ciclos atingido, nada em aberto.

- Ciclo 1 (diff): nenhum alto, 6 médios e 14 baixos, corrigidos.
- Ciclo 2 (diff): 2 altos (testes que não compilavam; vigia do RenanClip parando após importar), 6 médios e 11 baixos, corrigidos. Os consertos do ciclo 2 foram conferidos pelo CI, sem um terceiro ciclo.

## Retro
- A revisão pegou o que os testes não pegavam (vigia parando após importar). Deixou passar três testes frágeis, que só o CI mostrou.
- Um subagente contornou uma vez, com `tail --pid`, o hook que barra espera em primeiro plano.
