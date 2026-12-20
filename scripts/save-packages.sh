#!/usr/bin/env bash
# Refresh packages/*.txt from what is installed now. Run after installing or
# removing packages, then review with `git diff packages/`.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"

# Packages built from this repo's pkgbuilds/ are not AUR packages.
local_pkgs=$(sed -n 's/^pkgname=//p' "$repo"/pkgbuilds/*/PKGBUILD 2>/dev/null | sort -u)

pacman -Qqen > "$repo/packages/pacman.txt"
pacman -Qqem | grep -vxF -f <(printf '%s\n' $local_pkgs) | grep -v -- '-debug$' > "$repo/packages/aur.txt" || true

echo "Updated packages/pacman.txt ($(wc -l < "$repo/packages/pacman.txt")) and packages/aur.txt ($(wc -l < "$repo/packages/aur.txt"))."
git -C "$repo" --no-pager diff --stat -- packages/
