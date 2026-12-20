# Setup log

Hardware: Surface Go (1st gen), Pentium 4415Y, 1800×1200 screen at scale 2,
Type Cover, pen. Stock `linux` kernel, btrfs, greetd → tuigreet → uwsm → Hyprland
(Lua config, `~/.config/hypr/hyprland.lua`). Network: iwd + systemd-networkd.

## Plan

1. **Basics** ✅
2. **Tablet** ✅ (pending gesture test)
3. **linux-surface kernel** (optional: cameras, maybe better battery/suspend)
4. **Protection**: snapper + snap-pac, firewall, this repo ← do before step 3
5. **Look and feel**: GTK/Qt themes, cursor, touch-friendly waybar

## 1. Basics (2026-12-20) ✅

- Installed polkit-gnome, brightnessctl, pamixer, playerctl, wl-clipboard,
  cliphist, grim, slurp, swappy, hypridle, gvfs, udisks2, noto-fonts-emoji,
  pavucontrol.
- Autostart: polkit agent, waybar, hyprpaper, hypridle, cliphist watchers.
- `Super+R` → rofi (was the missing `hyprlauncher`).
- Keys: `Super+L` lock, `Print` / `Super+Shift+P` / `Super+Ctrl+P`
  screenshots, `Super+Shift+V` clipboard history.
- `hypridle.conf`: dim 2.5 min, lock 5, screen off 5.5, suspend 15.
- No network-manager-applet: it doesn't work with iwd (try `impala` / `iwgtk`).

## 2. Tablet (2026-12-20)

- power-profiles-daemon, bluez + blueman (tray applet autostarted).
- Auto-rotation: iio-sensor-proxy + `iio-hyprland-git` (AUR).
- On-screen keyboard: `wvkbd` (AUR), started hidden; toggle with `Super+K`
  or the ⌨ waybar button. It can't open by itself on text fields.
- Lock screen (`hyprlock.conf`) rewritten: the ML4W layout was off-screen at
  scale 2 and used a nonexistent font name.
- The on-screen keyboard can't appear over the lock screen, so
  `scripts/lock-if-cover.sh` only locks when the Type Cover is attached.
- Lid close → suspend (logind default), locks first; wake verified.
- yay-git broke when pacman moved to libalpm.so.16; replaced with `yay` 13.1.
- Touchscreen gestures: hyprgrass, as a local package (`pkgbuilds/hyprgrass`,
  pinned to Hyprland 0.57.2), loaded from `hyprland.lua`:
  3-finger swipe left/right = workspace, swipe up from bottom edge = show
  keyboard, 3-finger swipe down = hide keyboard, swipe in from left edge =
  launcher, 3-finger long-press + drag = move window.

## 4. Protection (2026-12-20, in progress)

- This repo (`~/dev/surface-arch`): packages, `/etc` files, dotfiles via chezmoi.
- Snapshots: snapper + snap-pac, config `root` for `/` only. No timeline
  snapshots; number cleanup keeps 20 (`snapper-cleanup.timer`). `ALLOW_USERS`
  so `snapper list` works without sudo.
- `/boot` is FAT and not in snapshots: hooks `04-boot-backup-pre` and
  `zy-boot-backup-post` rsync it into `/.bootbackup` around kernel changes.
- Rollback: `scripts/rollback.sh` (boot entries use `rootflags=subvol=@`, so
  `snapper rollback` doesn't fit). See `docs/recovery.md`.
- Bug found and fixed: `system/apply.sh` prompts read from the file list
  instead of the terminal.
- Snapshot #1: baseline after steps 1-2.
- snap-pac verified (pre/post pair #2/#3 from `pacman -S figlet`).
- Firewall: plain nftables, `system/etc/nftables.conf` (drop incoming except
  replies, ICMP, mDNS, DHCPv6). Drop-in `nftables.service.d/override.conf`
  adds RemainAfterExit/reload/stop, which Arch's unit lacks.
- **Todo:** push repo to GitHub.

## Fixes (2026-12-20)

- greetd: `--cmd` used backticks, which the shell ran as the greeter user, so
  tuigreet had no default session.
- Login screen replaced: regreet (greetd-regreet) inside a minimal Hyprland
  (`/etc/greetd/hyprland-greeter.lua`) so the on-screen keyboard works at
  login: shown when the Type Cover is detached, bottom-edge swipe / Super+K.
  regreet remembers the last session → "Hyprland (uwsm-managed)".
  First attempt failed at boot: a trailing `# comment` on the `command =` line
  broke greetd's (non-TOML) parser ("unexpected eof"); comments now go on
  their own lines. Verified: regreet login → uwsm session, services running.
  Test a greetd config without rebooting: `greetd --config FILE` as a normal
  user gets past parsing and stops at "Permission denied".
- uwsm session: waybar, hyprpaper, hypridle, cliphist are
  systemd user services (`system/user-services.txt`, graphical-session.target),
  blueman via XDG autostart;
  Super+M runs `uwsm stop`.
- Rotation reset the scale to 2: iio-hyprland sends
  `hl.monitor({output="eDP-1", transform=N})`, which only merges into a rule
  that names eDP-1. The config now has a named eDP-1 rule plus a catch-all.
- Keyboard layout `se` (Swedish Type Cover); console keymap was already sv-latin1.
- Scale 1.5 instead of "auto" (=2): 1200×800 logical. Gaps 3/6 instead of 5/20.
  `xwayland.force_zero_scaling` for sharp X11 apps.
- yay listed in `packages/aur.txt` (it is the AUR package, built with makepkg);
  `-debug` packages filtered out of the list.

## Sideload audit (2026-12-20)

Nothing outside pacman in /usr, /opt, /usr/local. Unowned files are generated
(caches, keyring, ldconfig links such as libvsscript.so) or ours (tracked here).
Exceptions: Claude Code in `~/.local/bin` (its own installer, self-updating);
ML4W sources in `~/ml4w` and `~/Downloads/hyprland-starter`. Mirror list added
to `system/etc/pacman.d/`.

## Notes

- `~/.config/hypr/hyprland.conf` and `conf/` are unused ML4W leftovers.
- waybar config and the wallpapers in `~/.config/ml4w/wallpapers` are also
  ML4W leftovers; replace in step 5.
