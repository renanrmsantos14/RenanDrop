#!/usr/bin/env bash
# Instala e abre o app (debug e release) no emulador; grava o logcat de cada abertura em smoke/.
set -u
mkdir -p smoke
fail=0
run() {
  local tag="$1" apk="$2"
  adb uninstall dev.renandrop.app >/dev/null 2>&1 || true
  adb install -r "$apk" || { echo "install falhou: $tag"; fail=1; return; }
  adb logcat -c
  adb shell am start -W -n dev.renandrop.app/.MainActivity
  sleep 12
  adb logcat -d > "smoke/$tag.log"
  if adb shell pidof dev.renandrop.app >/dev/null; then
    echo "== $tag: app vivo"
  else
    echo "== $tag: APP MORREU"; fail=1
  fi
  echo "---- crash ($tag) ----"
  grep -A40 -E "FATAL EXCEPTION|AndroidRuntime|did not then call" "smoke/$tag.log" | head -80
}
run debug android/app/build/outputs/apk/debug/app-debug.apk
run release android/app/build/release-debugsigned.apk
exit $fail
