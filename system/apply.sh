#!/usr/bin/env bash
# Copy system/etc/* into /etc and enable the listed systemd units.
# Shows a diff and asks before replacing a file that differs; keeps a .bak copy.
set -euo pipefail
if [[ $EUID -eq 0 ]]; then
    echo "Run as your normal user (not with sudo): it calls sudo itself, and" >&2
    echo "the user-service step needs your session." >&2
    exit 1
fi
cd "$(dirname "$0")"

changed=0
while IFS= read -r -d '' src; do
    dest="/${src#./}"            # ./etc/foo -> /etc/foo
    if [[ -e "$dest" ]] && sudo cmp -s "$src" "$dest"; then
        continue
    fi
    echo "==> $dest"
    if [[ -e "$dest" ]]; then
        sudo diff -u "$dest" "$src" || true
        read -rp "Replace $dest? [y/N] " ans </dev/tty   # stdin is the file list
        [[ "$ans" == [yY]* ]] || continue
        sudo cp -a "$dest" "$dest.bak"
    fi
    sudo install -Dm644 "$src" "$dest"
    changed=1
done < <(find ./etc -type f -print0)
[[ $changed == 1 ]] || echo "System files: nothing to change."

echo "==> Enabling system services"
sudo systemctl daemon-reload   # pick up new/changed unit files and drop-ins
grep -v '^\s*#' services.txt | xargs -r sudo systemctl enable --now
echo "==> Enabling user services"
grep -v '^\s*#' user-services.txt | xargs -r systemctl --user enable   # graphical units start with the next uwsm session
