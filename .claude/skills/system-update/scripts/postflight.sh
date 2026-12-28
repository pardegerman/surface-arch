#!/usr/bin/env bash
# After a system update: check that the deviations in docs/deviations.md
# still hold and the desktop is healthy. Read-only, needs no root.
#
# usage: postflight.sh [SINCE] [REPO_DIR]
#   SINCE: when the update started, for logs and crashes (default "-2h";
#          anything journalctl --since accepts)
set -uo pipefail

since=${1:--2h}
repo=${2:-$(cd "$(dirname "$0")/../../../.." && pwd)}
bad=0
ok()   { printf '  ok  %s\n' "$*"; }
warn() { printf '  !!  %s\n' "$*"; bad=$((bad+1)); }
info() { printf '  --  %s\n' "$*"; }

echo "== Reboot"
running=$(uname -r)
installed=$(pacman -Q linux | awk '{print $2}' | sed 's/\.arch/-arch/')
if [[ $running == "$installed"* ]]; then ok "running the installed kernel ($running)"
else warn "kernel updated ($installed) but running $running: reboot when convenient"; fi

echo "== Local packages (pkgbuilds/)"
for dir in "$repo"/pkgbuilds/*/; do
    name=$(basename "$dir")
    want=$(sed -n 's/^pkgver=//p' "$dir/PKGBUILD")-$(sed -n 's/^pkgrel=//p' "$dir/PKGBUILD")
    have=$(pacman -Q "$name" 2>/dev/null | awk '{print $2}')
    if [[ -z $have ]]; then warn "$name is not installed"
    elif [[ $have == "$want" ]]; then ok "$name $have (local build)"
    else warn "$name is $have, PKGBUILD says $want: replaced by a repo version or not rebuilt? See docs/deviations.md"; fi
done
hv=$(pacman -Q hyprland | awk '{print $2}'); pin=$(sed -n 's/^_hyprland=//p' "$repo/pkgbuilds/hyprgrass/PKGBUILD")
[[ ${hv%%-*} == "$pin" ]] && ok "hyprland $hv matches the hyprgrass pin" || warn "hyprland $hv vs hyprgrass pin $pin"
# The version pin can't show that a rebuild was missed (same Hyprland version,
# newer libraries), so ask the running Hyprland. Its ABI string must also match
# the installed headers, or the session predates the update and proves nothing.
hypr_header=/usr/include/hyprland/src/version.h
def() { sed -n "s/^#define $1  *\"\(.*\)\"/\1/p" "$hypr_header" 2>/dev/null; }
mm() { local v; v=$(def "$1"); printf '%s' "${v%.*}"; }
abi_installed="$(def GIT_COMMIT_HASH)_aq_$(mm AQUAMARINE_VERSION)_hu_$(mm HYPRUTILS_VERSION)_hg_$(mm HYPRGRAPHICS_VERSION)_hc_$(mm HYPRCURSOR_VERSION)_hlg_$(mm HYPRLANG_VERSION)"
abi_running=$(hyprctl version 2>/dev/null | sed -n 's/^Version ABI string: //p')
if [[ -z $abi_running ]]; then
    info "can't reach Hyprland: run this inside the desktop session to check that hyprgrass is loaded"
elif [[ $abi_running != "$abi_installed" ]]; then
    warn "the running Hyprland is not the installed build: log out and in, then run this again to check hyprgrass"
elif plugins=$(hyprctl plugin list 2>/dev/null); grep -q '^Plugin hyprgrass ' <<<"$plugins"; then
    ok "hyprgrass is loaded in the running Hyprland"
else
    warn "hyprgrass is not loaded (no touch gestures): cd $repo/pkgbuilds/hyprgrass && makepkg -Cfsri, then log out and in"
fi

echo "== Configs still valid"
Hyprland --verify-config --config ~/.config/hypr/hyprland.lua >/dev/null 2>&1 \
    && ok "hyprland.lua" || warn "hyprland.lua fails --verify-config"
Hyprland --verify-config --config /etc/greetd/hyprland-greeter.lua >/dev/null 2>&1 \
    && ok "greeter hyprland-greeter.lua" || warn "hyprland-greeter.lua fails --verify-config"
g=$(timeout 5 greetd --config /etc/greetd/config.toml 2>&1)
[[ $g == *"Permission denied"* ]] && ok "greetd config parses" || warn "greetd config: $(printf '%s' "$g" | tail -1)"

echo "== Services"
f=$(systemctl --failed --no-legend --plain | awk '{print $1}')
[[ -z $f ]] && ok "no failed system units" || warn "failed system units: $f"
f=$(systemctl --user --failed --no-legend --plain | awk '{print $1}')
[[ -z $f ]] && ok "no failed user units" || warn "failed user units: $f"
for u in $(grep -v '^\s*#' "$repo/system/user-services.txt"); do
    [[ $u == *.socket ]] && continue
    systemctl --user is-active -q "$u" || warn "user service $u not active"
done
systemctl is-active -q nftables && ok "nftables active" || warn "nftables not active"
st="${XDG_STATE_HOME:-$HOME/.local/state}/backup-home/last-success"
if [[ -e $st ]]; then
    h=$(( ($(date +%s) - $(stat -c %Y "$st")) / 3600 ))
    (( h < 72 )) && ok "last home backup ${h} h ago" || warn "last home backup ${h} h ago (docs/backup.md)"
else warn "no successful home backup yet (docs/backup.md)"; fi

echo "== Desktop workarounds"
journalctl --user -u hyprpaper --since "$since" --no-pager 2>/dev/null | grep -q 'has no target' \
    && warn "hyprpaper: 'no target' (config syntax changed again?)" || ok "hyprpaper: no 'no target' since $since"
[[ -s ~/.local/share/wallpapers/gruvbox-stripes.png ]] && ok "rendered wallpaper present" || warn "rendered wallpaper missing (chezmoi apply)"
cams=$(wpctl status 2>/dev/null | sed -n '/^Video/,/^Settings/p' | grep -c 'Built-in .* Camera')
[[ $cams -ge 2 ]] && ok "PipeWire offers both cameras" || warn "PipeWire offers $cams camera(s), expected 2"
journalctl --user -u wireplumber --since "$since" --no-pager 2>/dev/null | grep -q 'falling back to .*uncalibrated.yaml' \
    && warn "libcamera ignores /etc/libcamera tuning (uncalibrated fallback)" || ok "libcamera tuning not falling back since $since"
max=$(pw-dump 2>/dev/null | python3 -c '
import json,sys
m=0
for o in json.load(sys.stdin):
    p=(o.get("info") or {}).get("props") or {}
    if p.get("media.class")=="Video/Source":
        for f in (o["info"].get("params") or {}).get("EnumFormat",[]):
            m=max(m,f["size"]["width"])
print(m)' 2>/dev/null)
[[ ${max:-0} -gt 1280 ]] && ok "cameras offer sizes above 720p (max width $max)" \
    || warn "cameras capped at width ${max:-?}: full-range libcamera patch gone? See docs/deviations.md"

echo "== Crashes and logs since $since"
c=$(coredumpctl list --since "$since" --no-legend 2>/dev/null | awk '{print $NF" "$(NF-1)}' | sort -u)
[[ -z $c ]] && ok "no core dumps" || { warn "core dumps:"; printf '        %s\n' "$c"; }
e=$(journalctl -b -p err --since "$since" --no-pager -q 2>/dev/null | wc -l)
info "$e error-level journal lines this boot since $since (journalctl -b -p err)"

echo "== Files"
pac=$(find /etc -name '*.pacnew' -o -name '*.pacsave' 2>/dev/null)
[[ -z $pac ]] && ok "no .pacnew/.pacsave" || { warn ".pacnew/.pacsave to merge:"; printf '        %s\n' $pac; }
drift=0
while IFS= read -r -d '' src; do
    d="/${src#"$repo/system/"}"
    [[ -r $d ]] && ! cmp -s "$src" "$d" && { warn "live $d differs from the repo"; drift=1; }
done < <(find "$repo/system/etc" -type f -print0)
[[ $drift == 0 ]] && ok "/etc matches system/etc (readable files)"
# /boot and its copy /.bootbackup are root-only (fmask/dmask 0077, and rsync
# copies the modes), so check pacman's log instead: after the last kernel
# install/upgrade, the post-transaction backup hook must have run.
kline=$(grep -nE '\[ALPM\] (upgraded|installed) linux \(' /var/log/pacman.log | tail -1 | cut -d: -f1)
if [[ -n $kline ]]; then
    tail -n +"$kline" /var/log/pacman.log | grep -q "running 'zy-boot-backup-post.hook'" \
        && ok "/boot was copied to /.bootbackup after the last kernel change" \
        || warn "no /boot backup after the last kernel change (zy-boot-backup-post.hook didn't run?)"
else info "no kernel install found in pacman.log"; fi
info "latest snapshots:"; snapper -c root list --columns number,type,date,description 2>/dev/null | tail -2 | sed 's/^/        /'

echo
[[ $bad == 0 ]] && echo "== All checks passed" || echo "== $bad check(s) need attention"
