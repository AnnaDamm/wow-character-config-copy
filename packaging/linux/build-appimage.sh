#!/usr/bin/env bash
# Builds an AppImage from a compiled release binary.
#
# Usage: packaging/linux/build-appimage.sh [binary] [output.AppImage]
#   Without arguments it first runs "cargo build --release" and packages
#   target/release/wow-character-config-copy -> target/wow-character-config-copy-x86_64.AppImage.
#   With a binary path (as in CI) that binary is packaged as it is.
# appimagetool is downloaded to target/ on first use (or set APPIMAGETOOL=/path/to/appimagetool).
set -euo pipefail

APP=wow-character-config-copy
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
ARCH="${ARCH:-x86_64}"
if [ $# -ge 1 ]; then
  BIN="$1"
else
  echo "Building release binary …"
  (cd "$ROOT" && "${CARGO:-cargo}" build --release)
  BIN="$ROOT/target/release/$APP"
fi
OUT="${2:-$ROOT/target/$APP-$ARCH.AppImage}"
TOOL="${APPIMAGETOOL:-$ROOT/target/appimagetool-$ARCH.AppImage}"

if [ ! -x "$TOOL" ]; then
  echo "Downloading appimagetool …"
  mkdir -p "$(dirname "$TOOL")"
  curl -fsSL -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"
  chmod +x "$TOOL"
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APPDIR="$WORK/$APP.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps" "$APPDIR/usr/share/icons/hicolor/scalable/apps"

install -m755 "$BIN" "$APPDIR/usr/bin/$APP"
cp "$HERE/$APP.desktop" "$APPDIR/$APP.desktop"
cp "$HERE/$APP.desktop" "$APPDIR/usr/share/applications/"
cp "$HERE/$APP.png" "$APPDIR/$APP.png"
cp "$HERE/$APP.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/"
cp "$HERE/$APP.svg" "$APPDIR/usr/share/icons/hicolor/scalable/apps/"
ln -s "$APP.png" "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/wow-character-config-copy" "$@"
EOF
chmod +x "$APPDIR/AppRun"

mkdir -p "$(dirname "$OUT")"
# Extract-and-run: works without FUSE (CI, containers).
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" "$TOOL" --no-appstream "$APPDIR" "$OUT"
echo "Built $OUT"
