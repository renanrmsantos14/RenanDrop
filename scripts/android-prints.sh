#!/usr/bin/env bash
# Prints da tela principal, da lista única (copiados e arquivos, com itens de mentira), de Ajustes e da folha do Compartilhar, no tema claro e no escuro.
# Roda no CI, dentro do emulador, depois do android-smoke.sh. Saída em smoke/*.png.
set -euo pipefail
mkdir -p smoke
pkg=dev.renandrop.app

shot() { sleep "${2:-3}"; adb exec-out screencap -p > "smoke/$1.png"; }
# Rola a tela principal para baixo: "Recentes" fica depois da grade de aparelhos.
scroll_down() {
  local size w h
  size=$(adb shell wm size | grep -o '[0-9]*x[0-9]*' | tail -n 1)
  w=${size%x*}; h=${size#*x}
  adb shell input swipe $((w / 2)) $((h * 3 / 4)) $((w / 2)) $((h / 4)) 400
}
tour() {
  local suffix="$1"; shift
  adb shell am start -W -S -n "$pkg/.MainActivity" "$@"
  shot "main$suffix" 8
  bash scripts/android-tap.sh Ajustes
  shot "ajustes$suffix"
  scroll_down
  shot "ajustes-fim$suffix"
  adb shell input keyevent KEYCODE_BACK
  sleep 2
  scroll_down
  shot "recentes$suffix"
  # "Detalhes" abre o erro técnico do envio que falhou.
  bash scripts/android-tap.sh Detalhes || echo "Detalhes fora da tela: print sem o erro aberto"
  shot "recentes-detalhes$suffix"
}

# O smoke termina com o release instalado; o histórico de exemplo só existe no build de depuração.
adb uninstall "$pkg" >/dev/null 2>&1 || true
adb install android/app/build/outputs/apk/debug/app-debug.apk
# Sem isto o print sai coberto pelo pedido de notificação ou de bateria.
adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS || true
adb shell dumpsys deviceidle whitelist "+$pkg" || true

adb shell cmd uimode night no
tour "" --ez seed true
adb shell cmd uimode night yes
tour "-escuro"
adb shell cmd uimode night no

# Tocar no cartão de um arquivo recebido abre o arquivo no visualizador do sistema.
adb shell am start -W -S -n "$pkg/.MainActivity"
sleep 6
# Sobe um pouco a lista: o cartão sai de baixo do botão "Enviar".
adb shell input swipe 160 400 160 300 400
sleep 2
if bash scripts/android-tap.sh "Foto da praia.jpg" || { scroll_down; sleep 1; bash scripts/android-tap.sh "Foto da praia.jpg"; }; then
  shot "recentes-abre" 6
  adb shell dumpsys activity activities | grep -m 1 -i "ResumedActivity" > smoke/recentes-abre.txt || true
  cat smoke/recentes-abre.txt
  adb shell input keyevent KEYCODE_BACK
else
  echo "Foto da praia.jpg fora da tela: sem print do toque"
fi

# "Verificar atualizações" nos Ajustes responde na própria linha.
adb shell am start -W -S -n "$pkg/.MainActivity"
sleep 6
bash scripts/android-tap.sh Ajustes
sleep 2
scroll_down
sleep 1
scroll_down
if bash scripts/android-tap.sh "Verificar atualizações"; then
  shot "ajustes-atualizacao" 8
else
  echo "Verificar atualizações fora da tela: sem print"
fi

# Lista única: copiados e arquivos juntos. Os itens copiados são de mentira e só o build de depuração os cria (seed_clip).
# A mesma lista, a cada tela: com itens (claro), filtro Copiados, busca com resultado, busca sem resultado, pausada, escura e vazia.
# Cada passo reabre o app (-S) com o modo da semente; o banco sobrevive entre as aberturas. "empty" fica por último.
open_list() {
  adb shell am start -W -S -n "$pkg/.MainActivity" "$@"
  sleep 14
  scroll_down
}
adb shell cmd uimode night no
open_list --ez seed true --es seed_clip full
shot lista 2
if bash scripts/android-tap.sh "Copiados"; then
  shot lista-copiados 2
else
  echo "Filtro Copiados fora da tela: sem print"
fi
if bash scripts/android-tap.sh "Buscar copiados e arquivos"; then
  adb shell input text reuniao
  sleep 1
  adb shell input keyevent KEYCODE_BACK
  shot lista-busca 2
  adb shell input text zzzz
  sleep 1
  shot lista-busca-vazia 2
else
  echo "Campo de busca fora da tela: sem prints da busca"
fi
open_list --es seed_clip paused
shot lista-pausada 2
open_list --es seed_clip resume
adb shell cmd uimode night yes
open_list --es seed_clip full
shot lista-escuro 2
adb shell cmd uimode night no
open_list --es seed_clip empty
shot lista-vazia 2

# Ajustes, seção "Área de transferência" (canal aberto com a semente): rola até ela, claro e escuro.
settings_clip() {
  adb shell am start -W -S -n "$pkg/.MainActivity" --es seed_clip full
  sleep 14
  if bash scripts/android-tap.sh Ajustes; then
    sleep 2
    scroll_down
    shot "ajustes-clip$1" 2
    # A seção precisa estar na tela rolada: sem ela o print não prova nada.
    adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 || true
    if ! adb exec-out cat /sdcard/ui.xml 2>/dev/null | grep -q "Compartilhar imagens"; then
      echo "ERRO: seção \"ÁREA DE TRANSFERÊNCIA\" não apareceu em ajustes-clip$1" >&2
      adb shell input keyevent KEYCODE_BACK
      return 1
    fi
    adb shell input keyevent KEYCODE_BACK
  else
    echo "ERRO: Ajustes fora da tela: sem print de ajustes-clip$1" >&2
    return 1
  fi
}
adb shell cmd uimode night no
settings_clip ""
adb shell cmd uimode night yes
settings_clip "-escuro"
adb shell cmd uimode night no

# Folha do Compartilhar: três aparelhos de mentira (semente `peers`: a 1ª abertura grava, a 2ª liga a área de
# transferência de dois), o aviso de quem não copia e o resultado do Copiar com o aparelho fora da rede.
share_text() {
  adb shell am start -W -a android.intent.action.SEND -t text/plain \
    --es android.intent.extra.TEXT "'Reunião quinta, 14h30, sala 2'" -n "$pkg/.ShareActivity"
}
peer() { bash scripts/android-tap.sh "$1, Fora da rede: o envio espera ele voltar"; }
for _ in 1 2; do
  adb shell am start -W -S -n "$pkg/.MainActivity" --es seed_clip peers
  sleep 12
done
share_text
shot compartilhar 4
peer "Tablet Android"
shot compartilhar-sem-copia 2
peer "Notebook da Maria"
shot compartilhar-escolhidos 2
bash scripts/android-tap.sh Copiar
shot compartilhar-copiado 8
adb shell input keyevent KEYCODE_BACK
adb shell cmd uimode night yes
share_text
sleep 3
peer "Notebook da Maria"
shot compartilhar-escuro 2
adb shell input keyevent KEYCODE_BACK
adb shell cmd uimode night no

# Pareamento: o pedido de mentira só existe no build de depuração (seed_pair).
adb shell am start -W -S -n "$pkg/.MainActivity" --ez seed_pair true
shot parear 4
adb shell cmd uimode night yes
adb shell am start -W -S -n "$pkg/.MainActivity" --ez seed_pair true
shot parear-escuro 4
adb shell cmd uimode night no
