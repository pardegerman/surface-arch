#!/bin/bash
# Repairs the Type Cover after resume, but only what is broken; run by
# typecover-resume.service. Restarting a driver takes the keyboard away for
# seconds, and sometimes hangs the whole cover for 5-14 s, so a working
# keyboard is left alone.

driver=/sys/bus/usb/drivers/usbhid
keyboard=/dev/input/by-id/usb-Microsoft_Surface_Type_Cover-event-kbd
key_wait=10         # seconds; the password is usually typed within 3-7
unlock_wait=120

recent_kernel_log() { journalctl -k -b --since=-3min -o cat --no-pager; }

# True as soon as a key is pressed or released. An input event is 24 bytes;
# its type is the 9th 16-bit number, and 1 is a key (17 would be an LED).
key_seen() {
    local event
    while read -ra event; do
        [[ ${event[8]} == 1 ]] && return 0
    done < <(timeout "$key_wait" stdbuf -oL od -An -v -tu2 -w24 "$keyboard")
    return 1
}

restart() {
    local interface
    for interface; do
        [[ -e $driver/$interface ]] || continue
        echo "restarting $interface"
        echo "$interface" > "$driver/unbind"
        sleep 0.5
        echo "$interface" > "$driver/bind"
    done
}

# also started by `systemctl enable --now` (system/apply.sh): nothing to do
recent_kernel_log | grep -q 'Restarting tasks' || exit 0

for dev in /sys/bus/usb/devices/*; do
    [[ $(cat "$dev/product" 2>/dev/null) == "Surface Type Cover" ]] && cover=${dev##*/}
done
[[ -n $cover ]] || exit 0       # detached

# Rarely the keyboard sends nothing after a long sleep. That can't be told
# from nobody typing, so without a key press it is restarted to be safe.
if key_seen; then
    echo "keyboard works"
else
    restart "$cover:1.0" "$cover:1.1" "$cover:1.2"
fi

# The touchpad falls back to its basic mouse mode (jumpy, no three-finger
# paste) when the kernel failed to talk to it on the way in or out of sleep.
# It can wait until the password has been typed.
if recent_kernel_log | grep -qE 'hid-multitouch .*:045E:096F.* failed: -1$|usbhid .*:1\.3: suspend error'; then
    for (( i = 0; i < unlock_wait; i++ )); do
        pgrep -x hyprlock >/dev/null || break
        sleep 1
    done
    restart "$cover:1.3"
fi
