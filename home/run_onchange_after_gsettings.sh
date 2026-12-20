#!/bin/bash
# GTK look (Gruvbox). On Wayland GTK 3/4 read these from gsettings (dconf),
# not from settings.ini, so chezmoi runs this whenever the file changes.
# Packages: gruvbox-gtk-theme (pkgbuilds/), gruvbox-plus-icon-theme (AUR),
# capitaine-cursors.
command -v gsettings >/dev/null || exit 0
s() { gsettings set org.gnome.desktop.interface "$1" "$2"; }
s gtk-theme      'Gruvbox-Dark'
s icon-theme     'Gruvbox-Plus-Dark'
s cursor-theme   'capitaine-cursors'
s cursor-size    24
s color-scheme   'prefer-dark'
s font-name      'Fira Sans 11'
s monospace-font-name 'FiraCode Nerd Font Mono 11'
