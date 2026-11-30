# Puxar do PC pelo celular

- Nível: 2 (protocolo novo, duas telas, superfície de segurança)
- Etapa: 5 de 7 Construir
- Próximo passo: UI do PC (tarefa 3) · sozinho
- Branch e PR: t3/puxar-pastas-liberadas-celular · ainda não
- Protótipo: sem protótipo (UI segue os componentes existentes)
- Go: 30/11/2026 01:00 pela thread orquestradora, por delegação do Renan ("trabalhe sozinho até entregar"; ideia escolhida por ele). Entrega só como PR em rascunho.
- PROD: não se aplica (sem release, sem publicar)
- Atualizado: 30/11/2026 01:00

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 30/11/2026 | Pull reaproveita o envio por segmentos na mesma conexão aberta pelo celular, com 1 pista | não exige que o PC alcance o celular (NAT, dados móveis); retomada e hash por segmento vêm de graça | IA (autônomo) |
| 30/11/2026 | Duas chaves: pasta na lista branca e aparelho com `can_browse` (padrão desligado) | um aparelho pareado só para mandar arquivos não ganha acesso a pastas | IA (autônomo) |
| 30/11/2026 | Só arquivo por pull; até 4 GiB; listagem até 2.000; 60 req/min; 1 pull por aparelho | menor superfície que resolve o caso de uso | IA (autônomo) |
| 30/11/2026 | Id da pasta liberada aleatório (8 bytes) | revogar e liberar de novo invalida links antigos; o caminho real do PC não vai pelo fio | IA (autônomo) |
| 30/11/2026 | TOCTOU (trocar componente por symlink entre checar e abrir) aceito como risco local: o remoto não escreve nada; a conferência de dev/inode depois de abrir NÃO foi implementada (fica em Pendências) | quem consegue isso já escreve na pasta do PC | IA (autônomo) |

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | Núcleo Rust: lista branca, `can_browse`, resolução segura, roots/list/pull no servidor e no cliente | - | cenários 1 a 8 | `cargo test -p renandrop-core` | 4 | feito: 19 unitários + 3 e2e novos verdes (traversal, symlink, perfil, revogação, taxa, estranho) |
| 2 | CLI `roots`/`ls`/`pull` + e2e entre dois processos com pasta fictícia | 1 | cenário 3 e 4 | log do e2e | 4 | feito: dois processos `renandrop-cli`, pasta fictícia, 20 MB com SHA-256 igual, 5 ataques recusados (log no PR) |
| 3 | PC: Configurações > Pastas liberadas (liberar/revogar) e "Pode navegar" no menu do aparelho | 1 | liberar e revogar | print sob Xvfb | 4 | pendente |
| 4 | Android protocol: cliente roots/list/pull + interop com Rust | 1 | cenário 3 Kotlin↔Rust | `./gradlew :protocol:test` | 4 | pendente |
| 5 | Android app: tela de navegação com busca | 4 | cenário 9 | build + teste JVM; print se houver emulador | 4 | pendente |

## Pendências e fora de escopo
- Puxar pasta inteira; navegar no celular pelo PC.
- Conferir dev/inode do arquivo aberto contra o caminho checado (fecha o TOCTOU local).
- Ao liberar a pasta, a regra é: o perfil e o que está dentro dele são recusados; uma pasta que só contém o perfil (ex.: a home) pode ser liberada e o perfil some dela.

## Retro
-
