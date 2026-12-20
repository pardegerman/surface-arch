#!/usr/bin/env bash
# Set up a fresh Arch install from this repo. Safe to run again: every step
# skips what is already done.
#   ./install.sh            run everything
#   ./install.sh <step>...  run only some steps: packages yay aur local system dotfiles
set -euo pipefail
repo="$(cd "$(dirname "$0")" && pwd)"
steps=("${@:-packages yay aur local system dotfiles}")
steps=(${steps[*]})

want() { [[ " ${steps[*]} " == *" $1 "* ]]; }
say()  { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }

if want packages; then
    say "Official packages (packages/pacman.txt)"
    sudo pacman -S --needed - < "$repo/packages/pacman.txt"
fi

if want yay && ! command -v yay >/dev/null; then
    say "Building yay from the AUR"
    tmp=$(mktemp -d)
    git clone https://aur.archlinux.org/yay.git "$tmp/yay"
    (cd "$tmp/yay" && makepkg -si)
    rm -rf "$tmp"
fi

if want aur; then
    say "AUR packages (packages/aur.txt)"
    yay -S --needed - < "$repo/packages/aur.txt"
fi

if want local; then
    for dir in "$repo"/pkgbuilds/*/; do
        say "Local package: $(basename "$dir")"
        (cd "$dir" && makepkg -si --needed)
    done
fi

if want system; then
    say "System config (system/)"
    "$repo/system/apply.sh"
    # First copy of /boot (FAT, not in snapshots); the pacman hooks keep it
    # current after that. See docs/recovery.md.
    if [[ ! -d /.bootbackup ]]; then
        say "Copying /boot to /.bootbackup for snapshots"
        sudo rsync -a /boot/ /.bootbackup/
    fi
fi

if want dotfiles; then
    say "Dotfiles (chezmoi, source: $repo)"
    cfg="${XDG_CONFIG_HOME:-$HOME/.config}/chezmoi/chezmoi.toml"
    if [[ ! -f "$cfg" ]]; then
        mkdir -p "$(dirname "$cfg")"
        printf 'sourceDir = "%s"\n' "$repo" > "$cfg"
    fi
    chezmoi diff || true
    read -rp "Apply these dotfile changes? [y/N] " ans
    [[ "$ans" == [yY]* ]] && chezmoi apply
fi

say "Done."
