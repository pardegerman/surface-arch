#!/bin/bash
# Render the wallpaper SVG (AUR gruvbox-wallpaper) to a PNG for hyprpaper:
# hyprpaper's hyprgraphics fails to load this SVG ("couldn't load asset"),
# rsvg-convert renders it fine. 3200x1800 covers the screen in landscape
# (1800x1200) and portrait (1200x1800) without upscaling.
set -euo pipefail
src=/usr/share/backgrounds/gruvbox/gruvbox-dark-archlinux2-scalable.svg
dst="$HOME/.local/share/wallpapers/gruvbox-stripes.png"
if [[ ! -f $src ]]; then
    echo "wallpaper: $src missing (install gruvbox-wallpaper from the AUR)" >&2
    exit 0
fi
mkdir -p "${dst%/*}"
rsvg-convert -w 3200 -h 1800 "$src" -o "$dst"
