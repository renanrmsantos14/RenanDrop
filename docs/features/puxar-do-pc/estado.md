# Puxar do PC pelo celular

- Nível: 2 (protocolo novo, duas telas, superfície de segurança)
- Etapa: 7 de 7 Entregar (PR em rascunho)
- Próximo passo: Renan revisa o PR em rascunho e testa a tela "Pastas do PC" num aparelho Android · com você
- Branch e PR: t3/puxar-pastas-liberadas-celular · https://github.com/renanrmsantos14/RenanDrop/pull/6 (rascunho)
- Protótipo: sem protótipo (UI segue os componentes existentes)
- Go: 30/11/2026 01:00 pela thread orquestradora, por delegação do Renan ("trabalhe sozinho até entregar"; ideia escolhida por ele). Entrega só como PR em rascunho.
- PROD: não se aplica (sem release, sem publicar)
- Atualizado: 30/11/2026 05:24
- Versão: PC v0.0.4 · 30/11/2026 01:53; Android v0.0.2 · 30/11/2026 01:53

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 30/11/2026 | Pull reaproveita o envio por segmentos na mesma conexão aberta pelo celular, com 1 pista | não exige que o PC alcance o celular (NAT, dados móveis); retomada e hash por segmento vêm de graça | IA (autônomo) |
| 30/11/2026 | Duas chaves: pasta na lista branca e aparelho com `can_browse` (padrão desligado) | um aparelho pareado só para mandar arquivos não ganha acesso a pastas | IA (autônomo) |
| 30/11/2026 | Só arquivo por pull; até 4 GiB; listagem até 2.000; 60 req/min; 1 pull por aparelho | menor superfície que resolve o caso de uso | IA (autônomo) |
| 30/11/2026 | Id da pasta liberada aleatório (8 bytes) | revogar e liberar de novo invalida links antigos; o caminho real do PC não vai pelo fio | IA (autônomo) |
| 30/11/2026 | Erro ao liberar pasta inexistente vira "não encontrei a pasta X" em vez do erro cru do SO | mensagem para pessoa, não para programador | IA (autônomo) |
| 30/11/2026 | No Android, "Pastas do PC" entra no ⋯ do aparelho, abre um modal com trilha, busca no nível atual (sem acento/maiúscula), Voltar e Baixar; o download vira um recebimento normal (Transferências + Downloads/RenanDrop) | reaproveita modal, fila e MediaStore existentes; sem tela nova de navegação | IA (autônomo) |
| 30/11/2026 | E2E versionado em `scripts/e2e-puxar-do-pc.py` (pasta fictícia em /tmp, apagada no fim) | prova reproduzível citada em `verificar-transferencia` | IA (autônomo) |
| 30/11/2026 | Code-review (high): pull do Android entra na fila (um por vez, como o PC exige); listagem ordena antes de cortar (pastas primeiro) e lê no máximo 50.000 itens; "Tentar de novo" bloqueado em download pedido pelo aparelho; `.renandrop-partial` recusado também por caminho explícito | achados do code-review, corrigidos | IA (autônomo) |
| 30/11/2026 | TOCTOU (trocar componente por symlink entre checar e abrir) aceito como risco local: o remoto não escreve nada; a conferência de dev/inode depois de abrir NÃO foi implementada (fica em Pendências) | quem consegue isso já escreve na pasta do PC | IA (autônomo) |

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|
| 1 | Núcleo Rust: lista branca, `can_browse`, resolução segura, roots/list/pull no servidor e no cliente | - | cenários 1 a 8 | `cargo test -p renandrop-core` | 4 | feito: 19 unitários + 3 e2e novos verdes (traversal, symlink, perfil, revogação, taxa, estranho) |
| 2 | CLI `roots`/`ls`/`pull` + e2e entre dois processos com pasta fictícia | 1 | cenário 3 e 4 | log do e2e | 4 | feito: dois processos `renandrop-cli`, pasta fictícia, 20 MB com SHA-256 igual, 5 ataques recusados (log no PR) |
| 3 | PC: Configurações > Pastas liberadas (liberar/revogar) e "Pode navegar" no menu do aparelho | 1 | liberar e revogar | print sob Xvfb | 4 | feito: app Tauri real sob Xvfb + `renandrop-cli` como celular; recusa antes de permitir, modal de confirmação, liberar pelo seletor, revogar, pull de 17 MB com hash igual em Transferências ("Baixado pelo aparelho"), `../` recusado |
| 4 | Android protocol: cliente roots/list/pull + interop com Rust | 1 | cenário 3 Kotlin↔Rust | `./gradlew :protocol:test` | 4 | feito: `g_celularPuxaDaPastaLiberadaDoPc` verde contra o binário Rust (17 MiB, SHA igual, 3 ataques recusados em list e pull, revogação) |
| 5 | Android app: tela de navegação com busca | 4 | cenário 9 | build + teste JVM; print se houver emulador | 2 | parcial: `assembleDebug` + lint + `RemotePathTest` (3) verdes; sem emulador nem aparelho, a tela NÃO foi vista rodando |

## Pendências e fora de escopo
- Puxar pasta inteira; navegar no celular pelo PC.
- Busca feita no PC ou paginação: hoje a busca do celular só filtra os 2.000 primeiros itens da pasta.
- Nomes com `:` ou `\` (válidos no Linux/macOS) ficam fora da listagem: a recusa é global por causa do Windows (ADS). Decidir se vale relaxar fora do Windows.
- Revisão de segurança independente (subagente Opus) interrompida pelo limite de uso; houve autorrevisão + code-review high.
- Conferir dev/inode do arquivo aberto contra o caminho checado (fecha o TOCTOU local).
- Ao liberar a pasta, a regra é: o perfil e o que está dentro dele são recusados; uma pasta que só contém o perfil (ex.: a home) pode ser liberada e o perfil some dela.

## Retro
-
