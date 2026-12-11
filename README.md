# RenanDrop

App pessoal leve da família Renan* (RenanTalk, RenanSkip): envia arquivos e pastas entre os seus PCs (Linux e Windows) e o celular Android, pela rede local ou pelo Tailscale, e compartilha a área de transferência (texto, imagem e arquivo copiados) entre os mesmos aparelhos. Só aparelhos pareados trocam dados; tudo trafega cifrado.

## O que o app faz
- **Enviar e receber** arquivos e pastas, com retomada, em paralelo, pela LAN ou pelo Tailscale.
- **Área de transferência** (união com o antigo RenanClip): o que se copia num aparelho aparece nos outros pareados, com chave por aparelho para desligar, pausa geral e sem eco. Histórico único com busca (inclusive o texto lido nas imagens, por OCR local), fixar, copiar de novo e apagar.
- **Lista única** na janela: transferências e itens copiados juntos, com filtros Tudo, Copiados e Arquivos.
- **Lista rápida** pelo atalho global (padrão Ctrl+Alt+V) para colar um item antigo.
- **Trazer o histórico do RenanClip antigo** e encerrá-lo, com um clique, sem alterar o original e com caminho de volta.

Versão `v0.0.0` (o PATCH sobe a cada build de publicação). O app do PC procura atualizações no último release do GitHub e só instala binário com assinatura válida (`docs/release.md`).

No Windows, instale pelo `RenanDrop-win-Setup.exe` do [último release](https://github.com/renanrmsantos14/RenanDrop/releases/latest): ele cria o atalho no menu Iniciar, abre com o Windows e avisa quando há versão nova.

## Estrutura
| Pasta | O que é |
|---|---|
| `core/` | Núcleo em Rust: protocolo, cripto, pareamento, transferência, descoberta (mDNS + Tailscale), `renandrop-cli` |
| `docs/protocolo.md` | Especificação do protocolo (base do app Android) |
| `docs/release.md` | Release assinado (ed25519), atualização automática do app do PC, workflow `release.yml` (só manual), segredos e rotação de chave |
| `docs/decisoes.md` | Decisões (stack, Android, segurança, rede, desempenho, união com o RenanClip) |
| `app/` | App do PC (Tauri): janela, bandeja, captura e aplicação da área de transferência (`app/src/clip/`), lista rápida |
| `scripts/ui-mock/` | Mock da interface para prints sem compilar (`?scene=`, `?cs=`, `?theme=dark`) |
| `scripts/e2e-clip-*.py` | Ponta a ponta da área de transferência (Linux, Windows e importação do RenanClip antigo); rodam só no CI |
| `docs/features/app-completo/estado.md` | Estado da entrega por blocos (PRs) |

## Testes
```bash
cargo test -p renandrop-core                                   # pareamento, recusa, pasta/arquivo, retomada, rotas
cargo test -p renandrop-core --test clip --test clip_legado     # área de transferência: canal, histórico, importação do RenanClip
cargo test --release -p renandrop-core --test engine um_gigabyte -- --ignored --nocapture   # 1 GB + MB/s
```

## Segurança do repositório
Público. Chaves, keystores, `.env` e segredos nunca entram (ver `.gitignore`). As chaves de assinatura ficam fora do repositório.
