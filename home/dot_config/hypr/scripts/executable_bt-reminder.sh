#!/usr/bin/env bash
# Remind to switch Bluetooth off when it has been on for a while with
# nothing connected (it was switched on for earbuds and forgotten).
# Run every 10 min by bt-reminder.timer. Tapping the notification turns
# Bluetooth off; ignoring it asks again an hour later.
set -u
idle_min=30      # on, nothing connected, for this long -> remind
repeat_min=60    # then at most once per this many minutes

state="${XDG_STATE_HOME:-$HOME/.local/state}/bt-reminder"
mkdir -p "$state"
since="$state/idle-since" asked="$state/last-asked"
age_min() { echo $(( ($(date +%s) - $(stat -c %Y "$1")) / 60 )); }

if ! bluetoothctl show 2>/dev/null | grep -q 'Powered: yes'; then
    rm -f "$since" "$asked"; exit 0             # off: nothing to do
fi
if [[ -n $(bluetoothctl devices Connected 2>/dev/null) ]]; then
    rm -f "$since"; exit 0                      # in use (earbuds connected)
fi
[[ -e $since ]] || { touch "$since"; exit 0; }  # start counting now
(( $(age_min "$since") >= idle_min )) || exit 0
[[ -e $asked ]] && (( $(age_min "$asked") < repeat_min )) && exit 0

touch "$asked"
choice=$(timeout 120 notify-send -a Bluetooth -i bluetooth -t 115000 \
    --action=default="Turn off" \
    "Bluetooth is still on" \
    "Nothing has been connected for $(age_min "$since") minutes. Tap to turn it off.")
if [[ $choice == default ]]; then
    bluetoothctl power off >/dev/null && rm -f "$since" "$asked"
fi
