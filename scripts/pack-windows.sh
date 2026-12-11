#!/usr/bin/env bash
# Empacota o renandrop.exe já compilado com o Velopack (Windows, Git Bash). Não assina nem publica.
#   scripts/pack-windows.sh <renandrop.exe> <versão X.Y.Z> <pasta de saída>
# Sai: RenanDrop-win-Setup.exe, RenanDrop-X.Y.Z-full.nupkg e releases.win.json.
# A versão do vpk é a mesma do crate velopack em app/Cargo.toml.
set -euo pipefail
exe="$1"; versao="$2"; saida="$3"
raiz="$(cd "$(dirname "$0")/.." && pwd)"
vpk="$HOME/.dotnet/tools/vpk"
[ -x "$vpk" ] || [ -x "$vpk.exe" ] || dotnet tool install -g vpk --version 1.2.161
publicar="$(mktemp -d)"
trap 'rm -rf "$publicar"' EXIT
cp "$exe" "$publicar/renandrop.exe"
mkdir -p "$saida"
w() { cygpath -w "$1"; }
# Só o atalho do menu Iniciar; sem portátil e sem pacote de diferença (a assinatura cobre o inteiro).
"$vpk" pack --packId RenanDrop --packVersion "$versao" --packTitle RenanDrop --packAuthors "Renan Mendonça" \
  --packDir "$(w "$publicar")" --mainExe renandrop.exe --icon "$(w "$raiz/app/icons/icon.ico")" \
  --shortcuts StartMenuRoot --channel win --delta None --noPortable --outputDir "$(w "$saida")"
for f in RenanDrop-win-Setup.exe "RenanDrop-$versao-full.nupkg" releases.win.json; do
  [ -f "$saida/$f" ] || { echo "faltou $f"; ls -l "$saida"; exit 1; }
done
