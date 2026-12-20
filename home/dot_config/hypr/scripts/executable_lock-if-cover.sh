#!/bin/sh
# Lock the screen only when the Surface Type Cover is attached.
# Without it there is no way to type the password (the on-screen keyboard
# can't appear over the lock screen), so locking would lock you out.
# Usage: lock-if-cover.sh          -> lock if cover present
#        lock-if-cover.sh --check  -> just report, don't lock

if grep -q 'Name="Microsoft Surface Type Cover"' /proc/bus/input/devices; then
    [ "$1" = "--check" ] && { echo "cover attached: would lock"; exit 0; }
    pidof hyprlock >/dev/null || exec hyprlock
else
    [ "$1" = "--check" ] && { echo "cover detached: would NOT lock"; exit 0; }
    exit 0
fi
