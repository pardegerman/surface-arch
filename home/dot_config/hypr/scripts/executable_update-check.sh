#!/usr/bin/env bash
# Opened by the waybar update indicator: run the pre-update check, then
# offer what to do next (update with Claude, update directly, or close).
set -uo pipefail

repo="$HOME/dev/surface-arch"
skill="$repo/.claude/skills/system-update/scripts"
out=$(mktemp); trap 'rm -f "$out"' EXIT

bold() { printf '\033[1m%s\033[0m\n' "$*"; }

"$skill/preflight.sh" 2>&1 | tee "$out"

pending=$(sed -n 's/^== Pending updates: \([0-9]*\) from the repos, \([0-9]*\) from the AUR.*/\1 \2/p' "$out")
read -r nrepo naur <<<"${pending:-0 0}"
blocked=$(grep -E '^\s+!! (hyprland|libcamera) ->' "$out")

echo
bold "== What next"
if (( nrepo + naur == 0 )); then
    echo "Nothing to update."
    read -rsn1 -p "Press any key to close." _; echo
    exit 0
fi

echo "$nrepo update(s) from the repos, $naur from the AUR."
if [[ -n $blocked ]]; then
    echo
    bold "Don't run a plain 'pacman -Syu' yet:"
    echo "$blocked" | sed 's/^\s*!! /  /'
    echo "  Updating with Claude handles this (docs/deviations.md)."
fi
echo
echo "  [c] Update with Claude (recommended): guides the update, checks afterwards"
[[ -z $blocked ]] && \
echo "  [u] Update now myself: pacman -Syu, yay -Sua, then the after-update check"
echo "  [q] Close"
echo

while true; do
    read -rsn1 -p "Choice: " key; echo "$key"
    case $key in
        c|C)
            claude=$(command -v claude || echo "$HOME/.local/bin/claude")
            cd "$repo" && exec "$claude" "update the system" ;;
        u|U)
            [[ -n $blocked ]] && { echo "Not available: see above."; continue; }
            start=$(date '+%Y-%m-%d %H:%M:%S')
            echo; bold "== sudo pacman -Syu"
            sudo pacman -Syu || { echo "pacman stopped; nothing else was run."; break; }
            if (( naur > 0 )); then echo; bold "== yay -Sua"; yay -Sua; fi
            echo; bold "== After-update check (since $start)"
            "$skill/postflight.sh" "$start"
            echo
            echo "Anything marked !! above: ask Claude ('cd $repo && claude')."
            echo "A new kernel or systemd only runs after a reboot."
            break ;;
        q|Q|'') exit 0 ;;
        *) [[ -n $blocked ]] && echo "Press c or q." || echo "Press c, u or q." ;;
    esac
done
read -rsn1 -p "Press any key to close." _; echo
