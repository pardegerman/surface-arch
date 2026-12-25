#!/bin/sh
# Login screen for greetd (config.toml): regreet in a minimal Hyprland.
#
# The console is cleared (black, cursor hidden) before and after, so the
# moments without a graphical program on screen are plain black. (The
# firmware picture with the red bar is kept away by fbcon=nodefer on the
# kernel command line, see docs/deviations.md.)
printf '\033[H\033[2J\033[?25l'
# Hyprland's log goes to the journal (journalctl -t greeter), not to tty1,
# where it stayed visible between login and the desktop.
start-hyprland -- --config /etc/greetd/hyprland-greeter.lua 2>&1 | systemd-cat -t greeter
printf '\033[H\033[2J\033[?25l'
