#!/usr/bin/env bash
# Fabrique PlayNow-x86_64.AppImage à partir de target/release/playnow.
#
# Usage : packaging/linux/build-appimage.sh <dossier de sortie>
#
# Les bibliothèques graphiques (OpenGL, X11, Wayland) ne sont pas embarquées : elles viennent
# du système, comme pour toute application de bureau. L'AppImage reste ainsi petite et
# utilise les pilotes graphiques de la machine.
set -euo pipefail

OUT="${1:-dist}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="$ROOT/target/release/playnow"
WORK="$(mktemp -d)"
APPDIR="$WORK/PlayNow.AppDir"

[ -x "$BIN" ] || { echo "Compile d'abord : cargo build --release" >&2; exit 1; }

mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps" "$OUT"

cp "$BIN" "$APPDIR/usr/bin/playnow"
"$BIN" --export-icon "$APPDIR/usr/share/icons/hicolor/256x256/apps/playnow.png"
cp "$APPDIR/usr/share/icons/hicolor/256x256/apps/playnow.png" "$APPDIR/playnow.png"
cp "$ROOT/packaging/linux/playnow.desktop" "$APPDIR/playnow.desktop"
cp "$ROOT/packaging/linux/playnow.desktop" "$APPDIR/usr/share/applications/playnow.desktop"
ln -s usr/bin/playnow "$APPDIR/AppRun"

# appimagetool officiel (projet AppImage), version « continuous ».
TOOL="$WORK/appimagetool"
curl -fsSL -o "$TOOL" \
  https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x "$TOOL"

ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT/PlayNow-x86_64.AppImage"
echo "AppImage : $OUT/PlayNow-x86_64.AppImage"
