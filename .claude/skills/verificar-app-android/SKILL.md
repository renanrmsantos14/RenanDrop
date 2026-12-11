---
name: verificar-app-android
description: Verifica o app Android do RenanDrop (Kotlin nativo, módulo android/app: serviço, descoberta NSD, compartilhar, tile, notificações, MediaStore, versão, APK). Use ao mexer em android/ (app, protocol, gradle) ou em scripts/bump-version.py e scripts/build.sh, antes de commit ou PR.
---

# Verificar app Android (RenanDrop)

Rode de `android/`. Sempre filtre a saída. `/home` costuma estar quase cheio: apague `android/app/build` e `android/protocol/build` ao terminar.

## Ambiente
- `export JAVA_HOME=~/.gradle/jdks/eclipse_adoptium-17-amd64-linux.2` (JDK 17; o Gradle 8.9 do wrapper baixa em `~/.gradle`).
- SDK em `~/Android/Sdk`, apontado por `android/local.properties` (`sdk.dir=...`, fora do Git). Nada é instalado fora do worktree e de `~/.gradle`.
- A primeira execução precisa de rede (dependências); depois use `--offline`.

## Provas que rodam aqui (sem aparelho)
1. **Compila, lint e testes**:
   `./gradlew :app:assembleDebug :app:lintDebug :app:testDebugUnitTest :protocol:test 2>&1 | grep -E "^e: |FAIL|BUILD|Lint found|What went"`
   O lint tem `abortOnError`: qualquer erro derruba o build. Relatório em `app/build/reports/lint-results-debug.html`.
2. **Testes**: `app` (`RemotePathTest`: caminho, trilha, busca sem acento/maiúscula e mensagens de recusa da tela "Pastas do PC"; `DeliveryTest`: andamento até "Entregue" (`deliveryOf`, `DeliveryWatch`, motivo do "Tentando de novo", vários aparelhos); formatação, rótulos de estado/rota, ordem de endereços, destino digitado, pasta de recebimento, tema, versão) e `protocol` (interoperabilidade com o binário Rust, incluindo `g_celularPuxaDaPastaLiberadaDoPc`: roots/ls/pull, ataques `../` e `/etc/passwd` e revogação; retomada, recusa de não pareado). Contagem em `app/build/test-results` e `protocol/build/test-results`.
3. **R8 do release**: `./gradlew :app:assembleRelease` gera `app-release-unsigned.apk` sem chave (só prova que o R8 fecha).
4. **APK**: `app/build/outputs/apk/debug/app-debug.apk` (assinado com a chave debug padrão). Tamanho: `ls -l`. Manifesto: `~/Android/Sdk/build-tools/<v>/aapt2 dump badging <apk>` (pacote `dev.renandrop.app`, `versionName`, permissões).
5. **Versão**: `scripts/build.sh android` roda `scripts/bump-version.py --android` (sobe o PATCH de `android/version.properties` com data em America/Sao_Paulo; não mexe na versão do PC) e depois `assembleDebug`. `versionName` do APK tem de bater com o arquivo. A tela mostra `v0.0.N · dd/mm/aaaa HH:mm` (BuildConfig).

6. **Atualização do APK** (`Updater.kt`): `UpdaterTest` (comparação de versão, linha do `SHA256SUMS`). O release precisa trazer `RenanDrop.apk`, `RenanDrop.apk.version` e `SHA256SUMS` (`gh api repos/renanrmsantos14/renandrop/releases/latest --jq '[.assets[].name]'`).

7. **Recentes e Ajustes** (`Recents.kt`, `Rows.kt`, `openSettings` em `MainActivity.kt`): `RecentsTest` cobre cabeçalho de dia (Hoje, Ontem, data), soma de envios repetidos, tipo do arquivo (ícone), frase de cada falha e o histórico de exemplo. Tela: o `android-smoke` roda `scripts/android-prints.sh`, que instala o debug, abre com `--ez seed true` (troca o histórico por `sampleHistory`; só vale em build de depuração) e salva no artefato `main`, `ajustes`, `ajustes-fim`, `recentes` e `recentes-detalhes`, claro e `-escuro`, mais `recentes-abre` (toque no cartão da foto; `recentes-abre.txt` diz qual tela ficou na frente) e `ajustes-atualizacao` (toque em "Verificar atualizações": a linha do grupo Sobre mostra a resposta). Confira nos prints: ícone por tipo (imagem, documento, pacote, vários) e miniatura real em "Foto da praia.jpg" (o seed grava essa foto na galeria do emulador), nome inteiro em até 2 linhas, cartão "3 vezes", falha com contorno vermelho, frase em português e "Enviar de novo", botões embaixo do cartão, cabeçalhos HOJE/ONTEM, botão "Enviar" inteiro em `main` e só com o ícone em `recentes` (lista rolada); Ajustes em tela cheia com seta Voltar, grupos e sem rodapé Salvar. Com aparelho: `adb shell am start -S -n dev.renandrop.app/.MainActivity --ez seed true` (apaga o histórico real do aparelho de teste).

8. **Folha do Compartilhar** (`ShareActivity.kt`, `SendPanel.kt`, `copyShared` em `ClipSend.kt`): `ClipRulesTest` cobre quando Copiar fica disponível (`copyChoice`) e o texto do resultado; `ClipTest.copiaSoParaOsEscolhidos` e `SqliteClipStoreTest` provam que só o aparelho marcado recebe, inclusive depois de o outro religar. Prints `compartilhar*` (três aparelhos de mentira, `--es seed_clip peers` em duas aberturas): título "Compartilhar com…", Copiar e Enviar lado a lado, Copiar apagado com o motivo quando só o "Tablet Android" está marcado, resultado "Salvo no histórico" com o aparelho fora da rede. O menu Compartilhar do Android só pode ter um RenanDrop. O toque que copia de verdade em outro aparelho só se prova com dois aparelhos.

## Release assinado
Chave fora do repositório, por variáveis (`RENANDROP_KEYSTORE`, `RENANDROP_KEYSTORE_PASSWORD`, `RENANDROP_KEY_ALIAS`, `RENANDROP_KEY_PASSWORD`) ou `~/.config/RenanDrop-android/keystore.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`). Sem isso o release sai sem assinatura. Nunca commitar `.jks`, senha ou `keystore.properties` (o `.gitignore` já bloqueia; confira `git status`).

## O que NÃO se prova sem aparelho
Descoberta NSD real e MulticastLock, serviço em primeiro plano em segundo plano (Doze, bateria), tile na barra de configurações, folha de compartilhar vinda de outro app, notificações (Aceitar/Recusar, Abrir, Mostrar na pasta), cópia para `Downloads/RenanDrop` via MediaStore e pasta escolhida (SAF), início no boot, os toques de Recentes (toque no cartão ou na miniatura de um recebido abrindo o arquivo, Abrir, Ver na pasta, Tentar de novo, "Enviar de novo" até o arquivo chegar), Ajustes gravando na hora com o pedido "Reiniciar o serviço?" durante uma transferência (Cancelar devolve o controle ao valor anterior), a tela "Pastas do PC" (navegar, buscar, Baixar e o download chegando em Recentes e em `Downloads/RenanDrop`), Tailscale instalado, velocidade em Wi-Fi real. Diga "não provado" no PR.

## Com aparelho (adb)
- `adb devices`; `adb install -r app/build/outputs/apk/debug/app-debug.apk`.
- Abrir: `adb shell am start -n dev.renandrop.app/.MainActivity`. Compartilhar: `adb shell am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT "teste" -n dev.renandrop.app/.ShareActivity`.
- Log sem segredos: `adb logcat -d | grep -i renandrop | tail -50`. Serviço vivo: `adb shell dumpsys activity services dev.renandrop.app | head`.
- Fluxo mínimo: o aparelho aparece em na grade de aparelhos no PC e vice-versa → Parear → mesmo código de 6 dígitos nos dois → "É o mesmo código" → enviar um arquivo do PC (hash igual com `sha256sum` e `adb shell sha256sum /sdcard/Download/RenanDrop/<arquivo>`) e do celular pela folha de compartilhar.
- Confirmação de entrega: pela folha de compartilhar, a folha NÃO fecha ao tocar Enviar; mostra "Conectando…" → "Enviando para X · %" → "✓ Entregue para X" em verde e fecha sozinha em ~2 s. Com o PC fechado: "Tentando de novo" com o motivo e "Continua sozinho até X responder". Pelo app: aviso "Enviando…" e depois "✓ Entregue para X"; em Recentes o envio aparece como "Entregue". Notificação: "Entregue para X".
- Tile: puxe a barra de configurações, adicione "RenanDrop", toque com um aparelho online. Boot: ative "Iniciar com o aparelho", reinicie e confira a notificação do serviço.
- Tela sem aparelho online: sem Tailscale o app não mostra erro (só rede local). Teste "Adicionar por nome ou IP" com `100.x.x.x`.
- Pastas do PC: no PC ligue "Pode navegar" para o celular e libere uma pasta FICTÍCIA; no celular, ⋯ do PC › "Pastas do PC" → a pasta aparece → entrar, buscar sem acento, Voltar → Baixar um arquivo → aparece em Recentes e no `Downloads/RenanDrop` com hash igual. Revogar no PC → "Pastas do PC" mostra a recusa como instrução.
- Prints: `adb exec-out screencap -p > /tmp/x.png`.
- Atualização: instale um APK com versão menor que a do último release (mesma keystore) e abra o app → cartão "Versão X disponível" → Atualizar → percentual → permissão "Instalar apps desconhecidos" na 1ª vez → instalador do Android → app reabre com a versão nova no canto. Cancelar no instalador devolve o cartão.
