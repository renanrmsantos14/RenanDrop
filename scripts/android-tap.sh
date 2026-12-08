#!/usr/bin/env bash
# Toca no centro da view com o content-desc dado (o emulator-runner roda cada linha num sh à parte).
set -euo pipefail
adb shell uiautomator dump /sdcard/ui.xml >/dev/null
read -r x1 y1 x2 y2 < <(adb exec-out cat /sdcard/ui.xml | grep -o "content-desc=\"$1\"[^>]*bounds=\"[^\"]*\"" | head -1 | grep -o 'bounds="[^"]*"' | grep -o '[0-9]\+' | tr '\n' ' ')
adb shell input tap $(( (x1 + x2) / 2 )) $(( (y1 + y2) / 2 ))
