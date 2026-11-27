#!/usr/bin/env bash
# Installs the AppImage for the current user and adds a start menu entry
# (KDE Plasma, GNOME, … – anything following the freedesktop.org standards).
#
# Usage: packaging/linux/install-local.sh [path/to/wow-character-config-copy.AppImage]
set -euo pipefail

APP=wow-character-config-copy
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SRC="${1:-$ROOT/target/$APP-x86_64.AppImage}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
DEST="$HOME/Applications/$APP.AppImage"

mkdir -p "$HOME/Applications" "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" "$DATA/icons/hicolor/256x256/apps"
install -m755 "$SRC" "$DEST"
install -m644 "$HERE/$APP.svg" "$DATA/icons/hicolor/scalable/apps/$APP.svg"
install -m644 "$HERE/$APP.png" "$DATA/icons/hicolor/256x256/apps/$APP.png"
# Rewrite the Exec line (no sed: the path may contain characters special to sed)
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in
    Exec=*) printf 'Exec="%s"\n' "$DEST" ;;
    *) printf '%s\n' "$line" ;;
  esac
done < "$HERE/$APP.desktop" > "$DATA/applications/$APP.desktop"

# Refresh menus (whatever is available)
update-desktop-database "$DATA/applications" 2>/dev/null || true
if command -v kbuildsycoca6 >/dev/null; then kbuildsycoca6 2>/dev/null || true
elif command -v kbuildsycoca5 >/dev/null; then kbuildsycoca5 2>/dev/null || true; fi

echo "Installed $DEST"
echo "Start menu entry: $DATA/applications/$APP.desktop"
