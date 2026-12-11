# Release e atualização automática

O app do PC se atualiza sozinho a partir do último release do GitHub, e só instala o que estiver assinado com a chave do Renan. O repositório é público: a chave **pública** está no código; a **privada** nunca entra no repositório.

## Chave pública (embutida em `core/src/updater.rs`)

```
d79d8471bbe6e7793a0113f33fb630dcf09022fa0faa386b5f820b9fb359f2e7
```

Chave privada: `~/.config/RenanDrop-release/ed25519.key` (pasta 700, arquivo 600, hex). Faça backup num cofre (gerenciador de senhas): sem ela não há como assinar um release que os apps já instalados aceitem.

## O que o app verifica

1. Consulta `https://api.github.com/repos/renanrmsantos14/RenanDrop/releases/latest` via `curl` (ao abrir, a cada 6 h e pelo botão "Procurar agora"). Ignora rascunho e pré-lançamento.
2. A tag (`vX.Y.Z`) tem de ser **maior** que a versão em execução. Igual ou menor é descartada.
3. Baixa o binário da plataforma e o `<nome>.sig`: `renandrop-linux-x86_64`, `RenanDrop-X.Y.Z-full.nupkg` (app instalado no Windows) ou `renandrop-windows-x86_64.exe` (portátil antigo).
4. A assinatura ed25519 (`verify_strict`) é conferida contra a chave embutida. A mensagem assinada é
   `"renandrop-update-v1\n" + versão + "\n" + nome-do-asset + "\n" + SHA-256(binário)`.
   Por isso um binário antigo assinado não passa por "versão nova", e o binário do Windows não vale no Linux.
5. Assinatura ausente, inválida ou de outra chave: o arquivo é descartado, nada é instalado e a tela de Atualizações mostra o aviso.
6. Instalação: no app instalado do Windows, o pacote conferido vai para `%LOCALAPPDATA%\RenanDrop\packages` e o Velopack o aplica quando o app sai, reabrindo em seguida. Linux grava `<exe>.new` e renomeia sobre o executável (atômico, modo 755). O portátil do Windows renomeia o atual para `.old`, grava o novo e, se falhar, desfaz; o `.old` é apagado na próxima abertura. Depois o app reabre (`--relaunch`, espera a instância antiga liberar a porta de controle).
7. Há transferências em andamento: o app pergunta ("Esperar" ou "Instalar mesmo assim").

Havendo versão nova, a janela mostra o aviso "Versão X disponível" com o botão "Atualizar". Configurações > "Atualizações": versão atual, estado, "Procurar agora", "Instalar e reiniciar" e a opção "Procurar atualizações automaticamente" (padrão ligada). Desligada, só o botão procura.

Em builds de desenvolvimento (`debug_assertions`) dá para trocar a origem e a chave com `RENANDROP_UPDATE_URL` (aceita `file://`) e `RENANDROP_UPDATE_PUBKEY`. Em release essas variáveis são ignoradas e só `https` é aceito.

## Instalador do Windows (Velopack)

`RenanDrop-win-Setup.exe` instala em `%LOCALAPPDATA%\RenanDrop` sem pedir administrador, cria o atalho no menu Iniciar e a entrada em Programas instalados. Código em `app/src/installer.rs`; pacote em `scripts/pack-windows.sh` (o `vpk` e o crate `velopack` ficam na mesma versão).

- **Por cima do portátil**: a instalação encerra o RenanDrop que segura a porta de controle (o portátil) e passa a entrada `Run` e o menu de contexto para a cópia instalada. Um portátil aberto depois não os toma de volta. O `.exe` baixado pode ser apagado.
- **Desinstalar** tira o programa, o atalho, a entrada `Run` e o menu de contexto. As configurações e o histórico (`%APPDATA%\RenanDrop`) ficam, assim como o cache da janela (WebView2) em `%LOCALAPPDATA%\com.renanrmsantos14.renandrop`.
- **Atualização**: o Velopack só aplica. Consultar, baixar e conferir a assinatura ed25519 continua com o app, porque o feed do Velopack (`releases.win.json`) traz só o resumo do arquivo; ele nem vai para o release. Por isso não há pacote de diferença nem aplicação automática ao abrir.
- **Testar antes do release**: rótulo `instalador` no PR gera o `Setup.exe` como artefato do CI.

O `renandrop-windows-x86_64.exe` segue no release para os portáteis ainda em uso continuarem atualizando.

## Gerar a chave (uma vez)

```bash
mkdir -p -m 700 ~/.config/RenanDrop-release
cargo run -p renandrop-core --bin renandrop-cli -- keygen ~/.config/RenanDrop-release/ed25519.key
```

`keygen` nunca sobrescreve, grava a privada com modo 600 e imprime só a pública. Cole a pública em `PUBLIC_KEY_HEX` (`core/src/updater.rs`) e neste arquivo.

## Assinar e conferir

```bash
renandrop-cli sign   <arquivo> --key ~/.config/RenanDrop-release/ed25519.key --version X.Y.Z   # cria <arquivo>.sig
renandrop-cli verify <arquivo> --version X.Y.Z                                                # usa a chave embutida
```

O nome do arquivo precisa ser o nome do asset (`renandrop-linux-x86_64`, `renandrop-windows-x86_64.exe`, `RenanDrop-X.Y.Z-full.nupkg`), porque ele entra na mensagem assinada.

## Publicar

A versão do app é a de `app/version.json`. Quem sobe é o `release.yml`, no merge: não suba à mão no PR (`scripts/build.sh --sem-bump` para compilar localmente sem mexer nela).

**A. Pelo workflow** (automático: todo merge na `main` que mexe em `app/`, `core/`, `android/` ou nos `Cargo.*` sobe o PATCH, grava o commit `chore(release): versão X [skip ci]` na `main` e publica; o Android só sobe se `android/` mudou desde a última tag. Docs e CI não disparam. Para forçar uma versão: Actions > Release > Run workflow, na `main`). Compila Linux (ubuntu-22.04) e Windows, assina com o segredo, confere com a chave embutida e cria o release com `renandrop-linux-x86_64`, `.sig`, `renandrop-windows-x86_64.exe`, `.sig`, `RenanDrop-win-Setup.exe`, `RenanDrop-X.Y.Z-full.nupkg`, `.sig`, `RenanDrop.apk` (se houver keystore) e `SHA256SUMS`.

**B. À mão** (assina e confere só o Linux; para `--publicar` é obrigatório informar `RENANDROP_WIN_EXE` e `RENANDROP_WIN_PACOTE`, senão os apps do Windows mostram erro de atualização; o APK é opcional):

```bash
scripts/build.sh              # sobe o PATCH e compila
scripts/release.sh            # assina e confere em dist/vX.Y.Z (não publica)
scripts/release.sh --publicar # também roda gh release create
```

## O que o Renan faz uma vez (na interface do GitHub; a IA não cadastra segredos)

Settings > Secrets and variables > Actions > New repository secret:

| Segredo | Valor |
|---|---|
| `RELEASE_ED25519_KEY` | conteúdo de `~/.config/RenanDrop-release/ed25519.key` (hex, 64 caracteres) |
| `ANDROID_KEYSTORE_B64` | `base64 -w0 <keystore>.jks` |
| `ANDROID_KEYSTORE_PASSWORD` | senha da keystore |
| `ANDROID_KEY_ALIAS` | alias da chave |
| `ANDROID_KEY_PASSWORD` | senha da chave |

Sem os `ANDROID_*` o workflow avisa e publica sem o APK. Sem `RELEASE_ED25519_KEY` ele falha antes de publicar.

## Android

O APK sai como asset `RenanDrop.apk`, assinado com uma keystore guardada **fora** do repositório (ver `docs/android-assinatura.md`). O release também leva `RenanDrop.apk.version` (a versão de `android/version.properties`, que anda separada da tag do PC).

O app Android procura atualização ao abrir (no máximo a cada 6 h, em `Updater.kt`): lê os últimos releases do GitHub, pega o mais novo que tenha `RenanDrop.apk`, `RenanDrop.apk.version` e `SHA256SUMS` e, se a versão for maior que a instalada, mostra o aviso "Versão X disponível" no topo da tela. "Atualizar" baixa o APK, confere o SHA-256 com o `SHA256SUMS` e abre o instalador do Android (`PackageInstaller`). Na primeira vez o Android pede a permissão "Instalar apps desconhecidos" para o RenanDrop. Com transferências em andamento, o app pergunta antes. A mesma keystore é obrigatória: APK assinado com outra é recusado pelo Android. Releases antigos (sem o `.version`) são ignorados; para instalar um deles, baixe o `RenanDrop.apk` e instale por cima.

## Rotação da chave

1. Gere um novo par (`keygen` em outro arquivo) e publique um release **assinado com a chave antiga** que já embute a chave nova em `PUBLIC_KEY_HEX`. Quem atualiza passa a confiar na nova.
2. Só depois troque o segredo `RELEASE_ED25519_KEY` e os próximos releases com a chave nova.
3. Se a privada vazar: a rotação acima não é segura (o atacante assina também). Gere outra, publique um release manual avisando e peça a reinstalação manual do app; revogue o segredo antigo.

## Limites conhecidos

- `releases/latest` sem autenticação tem limite de 60 consultas por hora por IP; a cada 6 h não chega perto.
- Quem tiver a privada controla todos os apps instalados: trate-a como senha.
- Assinatura prova origem e integridade, não protege contra um release legítimo com defeito: o app não faz rollback automático.
