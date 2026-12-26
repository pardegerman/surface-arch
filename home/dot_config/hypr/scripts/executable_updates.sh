#!/usr/bin/env bash
# Waybar update indicator (custom/updates). Prints one JSON line:
#   hidden        nothing to update and no reboot pending
#   "updates"     N updates waiting
#   "attention"   an update needs care first (docs/deviations.md):
#                 hyprland (hyprgrass is pinned to its version) or libcamera
#                 from the repos (would replace the patched local build)
#   "reboot"      the installed kernel isn't the running one
# The tooltip (off in the bar: it sticks on touch) lists the updates; packages from the system-update skill's
# watch list are marked. Checks without root (checkupdates keeps its own
# copy of the sync databases). On a failed check, the last result is shown.
set -uo pipefail

repo="$HOME/dev/surface-arch"
watchfile="$repo/.claude/skills/system-update/watched-packages.txt"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/waybar-updates.json"
# the same result as data for the bar's update pop-up (popup_updates.py)
data="${XDG_CACHE_HOME:-$HOME/.cache}/updates-data.json"

repo_out=$(checkupdates --nocolor 2>/dev/null); rc=$?
# checkupdates: 0 = updates, 2 = none, anything else = the check failed
if (( rc != 0 && rc != 2 )); then
    [[ -s $cache ]] && cat "$cache" || echo '{"text": ""}'
    exit 0
fi
# AUR, minus packages built locally from pkgbuilds/
local_pkgs=$(sed -n 's/^pkgname=//p' "$repo"/pkgbuilds/*/PKGBUILD 2>/dev/null | tr -d "()'\"" | tr ' ' '\n')
aur_out=$(yay -Qua 2>/dev/null | grep -vwF -f <(printf '%s\n' $local_pkgs) || true)

pin=$(sed -n 's/^_hyprland=//p' "$repo/pkgbuilds/hyprgrass/PKGBUILD" 2>/dev/null)
running=$(uname -r)
installed=$(pacman -Q linux 2>/dev/null | awk '{print $2}' | sed 's/\.arch/-arch/')

REPO_OUT=$repo_out AUR_OUT=$aur_out PIN=$pin WATCHFILE=$watchfile \
RUNNING=$running INSTALLED=$installed DATA=$data python3 - <<'EOF' | tee "$cache.tmp"
import json, os, re, time

def parse(text, src):
    out = []
    for line in text.splitlines():
        p = line.split()
        if len(p) >= 4 and p[2] == "->":
            out.append((p[0], p[1], p[3], src))
    return out

ups = parse(os.environ["REPO_OUT"], "") + parse(os.environ["AUR_OUT"], "AUR")
try:
    watch = {l.strip() for l in open(os.environ["WATCHFILE"])
             if l.strip() and not l.startswith("#")}
except OSError:
    watch = set()
pin = os.environ["PIN"]

attention, lines, items = [], [], []
for name, old, new, src in sorted(ups):
    mark = ""
    if name == "hyprland" and pin and not new.startswith(pin + "-"):
        attention.append(f"hyprland {new}: hyprgrass is built for {pin}, rebuild it first")
        mark = "  ⚠"
    elif name == "libcamera":
        attention.append(f"libcamera {new} from the repos would replace the patched local build")
        mark = "  ⚠"
    elif name in watch:
        mark = "  •"
    lines.append(f"{name}  {old} → {new}{(' (' + src + ')') if src else ''}{mark}")
    items.append({"name": name, "old": old, "new": new, "aur": src == "AUR",
                  "mark": {"  ⚠": "care", "  •": "watched"}.get(mark, "")})

reboot = os.environ["RUNNING"] != os.environ["INSTALLED"] and os.environ["INSTALLED"] != ""
with open(os.environ["DATA"] + ".tmp", "w") as f:
    json.dump({"checked": int(time.time()), "updates": items, "attention": attention,
               "reboot": {"installed": os.environ["INSTALLED"], "running": os.environ["RUNNING"]}
                         if reboot else None}, f)
os.replace(os.environ["DATA"] + ".tmp", os.environ["DATA"])
icon_upd, icon_reboot = "\U000F06B0", "\U000F0709"   # md-update, md-restart
span = lambda g: f"<span font_family='FiraCode Nerd Font Propo' size='17pt' rise='-2pt'>{g}</span>"

tip = []
if attention:
    tip += ["<b>Needs care before updating:</b>"] + [f"⚠ {a}" for a in attention] + [""]
if reboot:
    tip += [f"<b>Reboot pending:</b> kernel {os.environ['INSTALLED']} installed, "
            f"{os.environ['RUNNING']} running", ""]
if lines:
    tip += [f"<b>{len(lines)} update(s)</b>   (• re-check after updating)"]
    tip += lines[:40] + ([f"… and {len(lines) - 40} more"] if len(lines) > 40 else [])
    tip += ["", "Click: the update pop-up"]

if attention:
    cls, text = "attention", f"{span(icon_upd)} {len(lines)}"
elif lines:
    cls, text = "updates", f"{span(icon_upd)} {len(lines)}"
elif reboot:
    cls, text = "reboot", span(icon_reboot)
else:
    cls, text = "", ""
esc = lambda s: s.replace("&", "&amp;").replace("<b>", "\0b").replace("</b>", "\0/b") \
                 .replace("<", "&lt;").replace(">", "&gt;").replace("\0b", "<b>").replace("\0/b", "</b>")
print(json.dumps({"text": text, "class": cls, "tooltip": "\n".join(esc(t) for t in tip)}))
EOF
mv -f "$cache.tmp" "$cache"
