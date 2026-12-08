#!/usr/bin/env bash
# Prints da tela principal, de "Recentes" (histórico de exemplo) e de Ajustes, no tema claro e no escuro.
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
if bash scripts/android-tap.sh "Foto da praia.jpg"; then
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
