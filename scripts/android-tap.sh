#!/usr/bin/env bash
# Toca no centro da view com o content-desc (ou o texto) dado (o emulator-runner roda cada linha num sh à parte).
# Guarda o dump em smoke/ui.xml para diagnóstico. Roda no CI, dentro do emulador.
set -euo pipefail
mkdir -p smoke
for _ in 1 2 3; do
  adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 || true
  adb exec-out cat /sdcard/ui.xml > smoke/ui.xml 2>/dev/null || true
  if xy=$(python3 - "$1" smoke/ui.xml <<'PY'
import re, sys, xml.etree.ElementTree as ET
try:
    nodes = ET.parse(sys.argv[2]).iter("node")
except ET.ParseError:
    sys.exit(1)
for n in nodes:
    if sys.argv[1] in (n.get("content-desc"), n.get("text")):
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", n.get("bounds")))
        print((x1 + x2) // 2, (y1 + y2) // 2)
        break
else:
    sys.exit(1)
PY
  ); then
    adb shell input tap $xy
    exit 0
  fi
  sleep 2
done
echo "view '$1' não encontrada" >&2
exit 1
