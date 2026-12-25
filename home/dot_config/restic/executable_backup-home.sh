#!/usr/bin/env bash
# Back up the home folder to the restic rest-server on the NAS (see
# docs/backup.md). backup-home.timer runs this every hour; it only backs up
# when the last successful backup is older than 20 hours, so it ends up daily
# and catches up as soon as the NAS is reachable again.
#
#   backup-home.sh              back up if due
#   backup-home.sh --now        back up now, whenever the last one was
#   backup-home.sh restic ARGS  run restic against the NAS repo, e.g.
#                               backup-home.sh restic snapshots
#
# Settings and secrets live in ~/.config/restic/env, which is not in the repo.
set -uo pipefail

conf="${XDG_CONFIG_HOME:-$HOME/.config}/restic"
state="${XDG_STATE_HOME:-$HOME/.local/state}/backup-home"
stamp="$state/last-success"
mkdir -p "$state"

notify() { notify-send -a Backup -u "$1" "Backup" "$2" 2>/dev/null || true; }
age_h() { [[ -e $1 ]] && echo $(( ($(date +%s) - $(stat -c %Y "$1")) / 3600 )) || echo 99999; }

if [[ ! -r $conf/env ]]; then
    echo "Not set up: $conf/env is missing (see docs/backup.md)."
    exit 0
fi
# Expected: BACKUP_URL_LAN, BACKUP_URL_TAILNET (rest:http://HOST:8000/USER/),
# RESTIC_REST_USERNAME, RESTIC_REST_PASSWORD, RESTIC_PASSWORD_FILE
# shellcheck source=/dev/null
source "$conf/env"
export RESTIC_REST_USERNAME RESTIC_REST_PASSWORD RESTIC_PASSWORD_FILE

# The first address that answers wins: the LAN at home, Tailscale when away.
# Tries for about a minute: after waking from hibernation the timer fires
# before Wi-Fi is back.
pick_repo() {
    local url try
    for try in 1 2 3 4 5 6; do
        for url in "${BACKUP_URL_LAN:-}" "${BACKUP_URL_TAILNET:-}"; do
            [[ -n $url ]] || continue
            curl -s -o /dev/null -m 5 "${url#rest:}" && { echo "$url"; return 0; }
        done
        (( try < 6 )) && sleep 10
    done
    return 1
}

if [[ ${1:-} == restic ]]; then
    shift
    RESTIC_REPOSITORY=$(pick_repo) || { echo "NAS not reachable." >&2; exit 1; }
    export RESTIC_REPOSITORY
    exec restic "$@"
fi

if [[ ${1:-} != --now ]]; then
    (( $(age_h "$stamp") >= 20 )) || exit 0
    # Low battery: wait for the charger.
    for bat in /sys/class/power_supply/BAT*; do
        [[ -r $bat/status ]] || continue
        if [[ $(<"$bat/status") == Discharging ]] && (( $(<"$bat/capacity") < 25 )); then
            echo "Battery low, skipping."
            exit 0
        fi
    done
fi

if ! RESTIC_REPOSITORY=$(pick_repo); then
    echo "NAS not reachable, skipping."
    # Remind once a day when the last backup is more than 3 days old.
    if (( $(age_h "$stamp") >= 72 && $(age_h "$state/last-reminder") >= 24 )); then
        last="never"; [[ -e $stamp ]] && last=$(date -r "$stamp" '+%a %d %b')
        notify normal "No backup since $last: the NAS hasn't been reachable."
        touch "$state/last-reminder"
    fi
    exit 0
fi
export RESTIC_REPOSITORY
via=Tailscale; [[ $RESTIC_REPOSITORY == "${BACKUP_URL_LAN:-}" ]] && via=LAN
echo "Backing up over $via…"

restic backup "$HOME" \
    --exclude-file "$conf/excludes" \
    --exclude-caches \
    --one-file-system \
    --tag auto \
    --no-scan \
    --quiet
rc=$?
# 3 = some files couldn't be read (e.g. a file vanished); the snapshot is
# still saved, so count it as done but say so.
if (( rc == 0 || rc == 3 )); then
    touch "$stamp"
    rm -f "$state/last-reminder"
    (( rc == 3 )) && notify normal "Backup saved, but some files couldn't be read (journalctl --user -u backup-home)."
    echo "Done."
    exit 0
fi
notify critical "Backup failed (restic exit $rc). See: journalctl --user -u backup-home"
exit "$rc"
