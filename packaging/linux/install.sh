#!/bin/sh
# Installs sympHH for the current user: no root needed.
#
#   ./install.sh              install or upgrade
#   ./install.sh --uninstall  remove it again (your settings are kept)
#
# The program goes to ~/.local/bin, where sympHH can update itself later.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
sizes="16 24 32 48 64 128 256 512"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/symphh" "$bin/symphh.old" "$data/applications/symphh.desktop"
    for size in $sizes; do
        rm -f "$data/icons/hicolor/${size}x${size}/apps/symphh.png"
    done
    rm -f "$data/icons/hicolor/scalable/apps/symphh.svg"
    echo "sympHH is removed. Settings stay in ~/.config/symphh; delete that folder too if you want them gone."
    exit 0
fi

mkdir -p "$bin" "$data/applications"
# Written beside the old program and renamed over it, so this also works
# while sympHH is running.
cp "$here/symphh" "$bin/symphh.installing"
chmod 755 "$bin/symphh.installing"
mv -f "$bin/symphh.installing" "$bin/symphh"

for size in $sizes; do
    dir="$data/icons/hicolor/${size}x${size}/apps"
    mkdir -p "$dir"
    cp "$here/icons/symphh-$size.png" "$dir/symphh.png"
done
mkdir -p "$data/icons/hicolor/scalable/apps"
cp "$here/icons/symphh.svg" "$data/icons/hicolor/scalable/apps/symphh.svg"

# The menu entry starts the program by its full path, so it works even when
# ~/.local/bin is not on the PATH.
sed "s|^Exec=.*|Exec=$bin/symphh|" "$here/symphh.desktop" > "$data/applications/symphh.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$data/icons/hicolor" >/dev/null 2>&1 || true

echo "sympHH is installed. Start it from your applications menu, or run: $bin/symphh"
