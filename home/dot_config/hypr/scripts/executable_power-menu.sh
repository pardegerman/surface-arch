#!/bin/bash
# Power menu (rofi). Replaces wlogout, which ML4W had sideloaded and whose
# "Exit" did `killall -9 Hyprland` instead of stopping the uwsm session.
# Started from the waybar power button.

choice=$(printf '%s\n' \
    "  Lock" \
    "  Suspend" \
    "  Log out" \
    "  Reboot" \
    "  Shut down" |
    rofi -dmenu -i -p "Power" -no-custom -theme-str 'window { width: 320px; } listview { lines: 5; }')

case "$choice" in
    *Lock)      loginctl lock-session ;;
    *Suspend)   systemctl suspend-then-hibernate ;;
    *"Log out") uwsm stop ;;
    *Reboot)    systemctl reboot ;;
    *"Shut down") systemctl poweroff ;;
esac
