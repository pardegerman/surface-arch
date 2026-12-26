#!/usr/bin/env bash
# Make shares of the NAS available as /mnt/nas/SHARE (SMB; docs/nas.md).
# They connect when opened and disconnect after 5 idle minutes.
#
#   scripts/nas-shares.sh SHARE...     set up exactly these shares
#   scripts/nas-shares.sh --login      type the NAS login again
#   scripts/nas-shares.sh --remove     remove all of it, also the login
#
# The share names end up in /etc/fstab and the login in /etc/nas-credentials
# (readable by root only). Neither is in the repo.
set -euo pipefail

host=${NAS_HOST:-nas}           # Tailscale name: works at home and away
fstab=${FSTAB:-/etc/fstab}
login=/etc/nas-credentials
begin="# >>> NAS shares (scripts/nas-shares.sh)"
end="# <<< NAS shares"

usage() { sed -n '2,/^set/{/^#/s/^# \{0,1\}//p}' "$0"; exit "${1:-0}"; }

ask_login() {
    local user password
    read -rp "User name on the NAS (empty: guest, for public shares): " user
    # Samba treats a user it doesn't know as a guest
    if [[ -z $user ]]; then user=guest password=
    else
        read -rsp "Password: " password; echo
        # the NAS disables file sharing for users without one
        [[ -n $password ]] || { echo "It needs a password: set one on the NAS (docs/nas.md)." >&2; exit 1; }
    fi
    # through stdin, so it is never visible in the process list
    printf 'username=%s\npassword=%s\n' "$user" "$password" |
        sudo sh -c "umask 077; cat > '$login'; chmod 600 '$login'"
}

fstab_line() {
    local name=${1// /\\040}    # fstab writes a space as \040
    # soft, echo_interval: give an error soon when the NAS is out of reach,
    # instead of hanging programs (and going to sleep)
    local options=noauto,nofail,_netdev,credentials=$login
    options+=,x-systemd.automount,x-systemd.idle-timeout=5min,x-systemd.mount-timeout=20s
    options+=,uid=$(id -u),gid=$(id -g),file_mode=0644,dir_mode=0755
    options+=,vers=3.1.1,soft,echo_interval=15,nosuid,nodev
    options+=,x-gvfs-show,x-gvfs-notrash
    echo "//$host/$name /mnt/nas/$name cifs $options 0 0"
}

without_block() { sed "\|^$begin|,\|^$end|d" "$fstab"; }

units() {       # the current automount units
    sed -n "\|^$begin|,\|^$end|p" "$fstab" | awk '$3 == "cifs" { print $2 }' |
        while IFS= read -r path; do
            systemd-escape --path --suffix="$1" "$(printf '%b' "${path//\\040/ }")"
        done
}

install_fstab() {   # new content on stdin
    local new; new=$(mktemp)
    cat > "$new"
    # never write a table that lost or changed another line
    if ! diff -q <(without_block) <(fstab=$new; without_block) >/dev/null; then
        echo "Refusing to change other lines of $fstab." >&2; rm "$new"; exit 1
    fi
    mapfile -t old < <(units automount; units mount)
    (( ${#old[@]} )) && { sudo systemctl stop "${old[@]}" || true; }   # may not be loaded
    sudo cp -a "$fstab" "$fstab.before-nas"
    sudo tee "$fstab" < "$new" >/dev/null
    rm "$new"
    sudo systemctl daemon-reload
}

case ${1:-} in
    ""|-h|--help) usage ;;
    --login) ask_login; echo "Saved."; exit ;;
    --remove)
        without_block | install_fstab
        sudo rm -f "$login"
        echo "Removed."; exit ;;
    -*) usage 1 >&2 ;;
esac

for share; do
    [[ $share =~ ^[[:alnum:]_.\ -]+$ && $share != .* ]] || { echo "Not a share name: $share" >&2; exit 1; }
done
if ! timeout 5 bash -c "</dev/tcp/$host/445" 2>/dev/null; then
    echo "$host doesn't answer on the SMB port (445). See docs/nas.md, \"On the NAS\"." >&2
    exit 1
fi
command -v mount.cifs >/dev/null || sudo pacman -S --needed cifs-utils
sudo test -e "$login" || ask_login

{ without_block; echo "$begin"; for share; do fstab_line "$share"; done; echo "$end"; } | install_fstab
mapfile -t new < <(units automount)
sudo systemctl start "${new[@]}"

for share; do
    if ls "/mnt/nas/$share" >/dev/null 2>&1; then
        echo "ok      /mnt/nas/$share"
    else
        echo "FAILED  /mnt/nas/$share   (wrong name or login? sudo journalctl -k -n 20)"
        failed=1
    fi
done
if [[ -n ${failed:-} ]]; then
    echo "To try another login: scripts/nas-shares.sh --login, then open the folder again."
    exit 1
fi
