#!/usr/bin/env bash
# Before a system update: list pending repo and AUR updates and flag the ones
# that touch this machine's deviations from plain Arch (docs/deviations.md).
# Needs no root: syncs a private copy of the sync databases, like checkupdates.
#
# usage: preflight.sh [REPO_DIR]     (default: the repo this script lives in)
set -uo pipefail

repo=${1:-$(cd "$(dirname "$0")/../../../.." && pwd)}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

say()  { printf '%s\n' "$*"; }
flag() { printf '  !! %s\n' "$*"; }
note() { printf '  -- %s\n' "$*"; }

# ---- pending repo updates (private db copy; never touches the real one) ----
mkdir -p "$tmp/db"
ln -s /var/lib/pacman/local "$tmp/db/local"
sync() { fakeroot -- pacman -Sy --dbpath "$tmp/db" --logfile /dev/null "$@" >/dev/null 2>"$tmp/sync.err"; }
# pacman's download sandbox (Landlock + the alpm user) can't start in some
# restricted shells (e.g. Claude Code's); for this throwaway copy of the
# sync databases it's fine to retry without it.
sync || sync --disable-sandbox || {
    say "Could not sync package databases:"; cat "$tmp/sync.err"; exit 1; }
pacman -Qu --dbpath "$tmp/db" 2>/dev/null | sort > "$tmp/repo.txt"

# ---- pending AUR updates (yay only queries the AUR here) ----
yay -Qua 2>/dev/null | sort > "$tmp/aur.txt" || true

# local packages (built from pkgbuilds/) are not AUR packages
local_pkgs=$(sed -n 's/^pkgname=//p; /^pkgname=(/,/)/p' "$repo"/pkgbuilds/*/PKGBUILD 2>/dev/null \
    | tr -d '()' | tr ' ' '\n' | sed 's/^pkgname=//' | grep -v '^$' | sort -u)
grep -vwF -f <(printf '%s\n' $local_pkgs) "$tmp/aur.txt" > "$tmp/aur2.txt" || true

n_repo=$(wc -l < "$tmp/repo.txt"); n_aur=$(wc -l < "$tmp/aur2.txt")
say "== Pending updates: $n_repo from the repos, $n_aur from the AUR"
cat "$tmp/repo.txt" "$tmp/aur2.txt" | sed 's/^/   /'

new_ver() { awk -v p="$1" '$1==p {print $4}' "$tmp/repo.txt" "$tmp/aur2.txt" | head -1; }

# ---- deviations ----
say ""
say "== Checks against docs/deviations.md"
flags=0

# hyprgrass is pinned to one Hyprland version
pin=$(sed -n 's/^_hyprland=//p' "$repo/pkgbuilds/hyprgrass/PKGBUILD")
hypr_header=/usr/include/hyprland/src/version.h
hv=$(new_ver hyprland)
hvb=${hv%%-*}
if [[ -z $hv ]]; then
    note "hyprland: no update (hyprgrass pin: $pin)."
elif [[ $hvb == "$pin" ]]; then
    # Same version, new package release: pacman accepts it, but plugins also carry
    # the major.minor of these libraries (__hyprland_api_get_client_hash in
    # PluginAPI.hpp) and only load if they match what Hyprland was built with.
    changed=() unknown=()
    for lib in aquamarine hyprutils hyprgraphics hyprcursor hyprlang; do
        old=$(sed -n "s/^#define ${lib^^}_VERSION  *\"\(.*\)\"/\1/p" "$hypr_header" 2>/dev/null)
        new=$(new_ver "$lib"); [[ -n $new ]] || new=$(pacman -Q "$lib" 2>/dev/null | awk '{print $2}')
        new=${new#*:}; new=${new%-*}
        if [[ -z $old || -z $new ]]; then unknown+=("$lib")
        elif [[ ${old%.*} != "${new%.*}" ]]; then changed+=("$lib $old -> $new"); fi
    done
    if (( ${#changed[@]} )); then
        flag "hyprland -> $hv (same version, repackaged): pacman accepts it, but hyprgrass must be rebuilt or it won't load."
        for c in "${changed[@]}"; do note "built against: $c"; done
    elif (( ${#unknown[@]} )); then
        flag "hyprland -> $hv (same version, repackaged): could not compare ${unknown[*]}; rebuild hyprgrass to be safe."
    else
        note "hyprland -> $hv (same version, repackaged): hyprgrass still matches (no action)."
    fi
    if (( ${#changed[@]} + ${#unknown[@]} )); then
        note "After pacman -Syu: cd $repo/pkgbuilds/hyprgrass && makepkg -Cfsri, then log out and in."
        flags=$((flags+1))
    fi
else
    flag "hyprland -> $hv, but hyprgrass is built for $pin: pacman will refuse the update."
    pins=$(curl -sf https://raw.githubusercontent.com/horriblename/hyprgrass/main/hyprpm.toml || true)
    if [[ -n $pins ]]; then
        c=$(printf '%s\n' "$pins" | grep -oE "\[\"v?$hvb\", *\"[0-9a-f]{40}\"\]" | grep -oE '[0-9a-f]{40}' | head -1)
        if [[ -n $c ]]; then
            note "hyprgrass has a pin for $hvb: commit $c -> update _hyprland/_commit and rebuild, then upgrade."
        else
            note "hyprgrass has NO pin for $hvb yet. Options: wait, or remove hyprgrass for now, or IgnorePkg=hyprland."
        fi
    else
        note "could not fetch hyprgrass's hyprpm.toml to look for a matching pin."
    fi
    flags=$((flags+1))
fi

# libcamera: the local package carries a fix (in 0.8.0) and a local patch (not upstream)
lv=$(new_ver libcamera)
if [[ -n $lv ]]; then
    flag "libcamera -> $lv from the repos will replace the local 0.7.2-4.x package."
    note "The crash fix is in 0.8.0; the full-range (above 720p) patch is NOT upstream."
    note "Before upgrading: check whether $lv still caps video at 720p (see docs/deviations.md)."
    flags=$((flags+1))
else
    note "libcamera: repos still behind the local package (no action)."
fi

# packages whose updates can invalidate a config workaround: check after updating
mapfile -t watch < <(grep -vE '^\s*(#|$)' "$(dirname "$0")/../watched-packages.txt")
for p in "${watch[@]}"; do
    v=$(new_ver "$p"); [[ -n $v ]] && { flag "$p -> $v: re-check its row in docs/deviations.md after updating."; flags=$((flags+1)); }
done

# major version bumps deserve a look at the release notes
awk '{split($2,a,"[.-]"); split($4,b,"[.-]"); if (a[1]!=b[1]) print $1" "$2" -> "$4}' "$tmp/repo.txt" "$tmp/aur2.txt" \
    | while read -r line; do flag "major version change: $line"; done

# ---- state worth knowing before the update ----
say ""
say "== Before updating"
pac=$(find /etc -name '*.pacnew' -o -name '*.pacsave' 2>/dev/null)
[[ -n $pac ]] && { flag "unmerged .pacnew/.pacsave files:"; printf '     %s\n' $pac; } || note "no .pacnew/.pacsave files."
drift=0
while IFS= read -r -d '' f; do
    d="/${f#"$repo/system/"}"
    [[ -r $d ]] && ! cmp -s "$f" "$d" && { flag "live $d differs from the repo"; drift=1; }
done < <(find "$repo/system/etc" -type f -print0)
[[ $drift == 0 ]] && note "/etc files from system/etc match the repo (readable ones)."
(cd "$repo" && [[ -n $(git status --porcelain) ]]) && flag "the repo has uncommitted changes" || note "repo is clean."
last=$(snapper -c root list --columns number,type,date,description 2>/dev/null | tail -1)
[[ -n $last ]] && note "latest snapshot: $last"
running=$(uname -r); installed=$(pacman -Q linux | awk '{print $2}' | sed 's/\.arch/-arch/')
[[ $running != "$installed"* ]] && flag "running kernel $running, installed $installed: reboot pending from an earlier update."

say ""
say "== $flags pending update(s) touch a deviation"
