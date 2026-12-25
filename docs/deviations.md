# Deviations from plain Arch

Everything on this machine that an ordinary `pacman -Syu` doesn't take care
of by itself. The `system-update` skill (`.claude/skills/system-update/`)
reads this file; `scripts/preflight.sh` there checks the "watch" packages.
Keep it current: add a row when a workaround is added, remove it when it's
dropped (and say so in `setup-log.md`).

## Local packages (`pkgbuilds/`)

pacman never updates these; they only change when their PKGBUILD does.

| Package | Why it's local | Watch | What to do |
|---|---|---|---|
| `hyprgrass` | Hyprland plugin, built against one exact Hyprland version; hard dependency `hyprland=0.57.2` | `hyprland` | A Hyprland update is refused while hyprgrass is installed. Find the hyprgrass commit for the new version in its `hyprpm.toml` (`commit_pins`), update `_hyprland`/`_commit`, then: `sudo pacman -R hyprgrass`, `sudo pacman -Syu`, `makepkg -sri`, log out and in. No pin yet: hold Hyprland or run without gestures for a while. |
| `gruvbox-gtk-theme` | AUR's `-git` package pulls in gtk2 for a GTK 2 engine we don't need; pinned to one upstream commit | (none) | Optional: move `_commit`/`pkgver` to a newer upstream commit now and then. |
| `libcamera`, `libcamera-ipa`, `libcamera-tools` (0.7.2-4.2) | 1) upstream fix b7a4bfe (IPU3 abort that crashed WirePlumber), in libcamera 0.8.0; 2) **local** patch advertising the full output range for video streams (PipeWire was capped at 720p), not upstream | `libcamera` | When Arch ships 0.8.x, pacman replaces the local package (4.x sorts below 0.8). Fix 1 comes with it; patch 2 does **not**: check whether 0.8.x still caps video at 720p (`ipu3.cpp`, `kViewfinderSize` in the VideoRecording case). If yes, rebase the local package on Arch's 0.8.x PKGBUILD with only patch 2 and add `libcamera` to `IgnorePkg` until it's built; if no, delete `pkgbuilds/libcamera`. |

## Configuration workarounds

These survive updates, but an update can make them wrong or unnecessary.

| Where | What / why | Watch | Check after updating |
|---|---|---|---|
| `home/dot_config/hypr/hyprpaper.conf` | hyprpaper ≥ 0.8 block syntax (`wallpaper { … }`); old lines are silently ignored | `hyprpaper` | Wallpaper shows; `journalctl --user -u hyprpaper` has no "no target". |
| `home/run_onchange_after_wallpaper.sh` | hyprpaper can't load the wallpaper SVG, so it's rendered to PNG | `hyprpaper`, `hyprgraphics`, `gruvbox-wallpaper` | Wallpaper shows. If hyprpaper loads the SVG directly one day, this can go. |
| `home/dot_config/hypr/hyprland.lua` | Lua config; named `eDP-1` monitor rule for iio-hyprland rotation | `hyprland` | `Hyprland --verify-config --config ~/.config/hypr/hyprland.lua` |
| `system/etc/greetd/*.toml` | greetd's parser isn't full TOML: no trailing `# comments` | `greetd` | `greetd --config /etc/greetd/config.toml` as a normal user stops at "Permission denied", nothing else |
| `system/etc/greetd/regreet.css` | Desktop colours; fields shrunk with margins because regreet hard-codes 45 px rows | `greetd-regreet`, `gruvbox-gtk-theme` | `regreet --demo -l /tmp/regreet.log` looks right (fields 35 px, yellow Login) |
| `system/etc/greetd/hyprland-greeter.lua` | Minimal Hyprland for the login screen | `hyprland` | `Hyprland --verify-config --config /etc/greetd/hyprland-greeter.lua` |
| same file, `GDK_DEBUG=no-portals` | regreet would start xdg-desktop-portal-hyprland, which segfaults when the greeter's Hyprland exits after login (a core dump every boot) | `xdg-desktop-portal-hyprland`, `gtk4` | No `xdg-desktop-portal-hyprland` core dump from user `greeter` after a reboot (`coredumpctl list`). If the portal gets fixed upstream, the line can go. |
| `system/etc/firefox/policies/policies.json` | PipeWire cameras on (off upstream); default camera size 1280x720 | `firefox` | `about:policies` active; cameras listed in a camera test page |
| `system/etc/bluetooth/main.conf` | `AutoEnable=false`: Bluetooth stays off at boot (the tray's off doesn't survive a reboot); on from the tray for earbuds | `bluez` | A bluez update leaves `main.conf.pacnew`: merge it, keep `AutoEnable=false`. After a reboot, `bluetoothctl show` says `Powered: no`. |
| `system/etc/libcamera/ipa/ipu3/{ov5693,ov8865}.yaml` | Higher auto-exposure target; libcamera has no tuning for these sensors | `libcamera` | Files still load (no "not found … falling back to uncalibrated.yaml" in `journalctl --user -u wireplumber`). If upstream ever ships real tuning for these sensors, compare and probably drop ours. |
| `system/etc/nftables.conf` + `nftables.service.d/override.conf` | Arch's unit lacks RemainAfterExit/reload/stop | `nftables` | `systemctl status nftables`; `sudo nft list ruleset` |
| `system/etc/systemd/system/typecover-resume.service` | The Type Cover sometimes wakes from sleep/hibernate in its basic mouse mode (kernel: `hid-multitouch … usb_submit_urb(ctrl) failed`): jumpy pointer, no multi-finger taps. After every resume the touchpad's driver is restarted (hid-multitouch unbind/bind), which switches it back to precision mode | `linux` | After a few sleeps a three-finger tap still pastes. If the kernel error stops appearing after resumes for a long time (`journalctl -k \| grep usb_submit_urb`), try without the service. Don't re-authorize the whole USB device instead: that left the touchpad dead until re-attached. |
| snapper `/boot` backup hooks | `/boot` (FAT) isn't in snapshots; hooks rsync it to `/.bootbackup` around kernel changes | `linux`, `systemd` | `/.bootbackup` updated after a kernel update |

## Not from a repo, on purpose

| What | Note |
|---|---|
| Claude Code in `~/.local/bin` | Its own installer, self-updating. Not pacman's business. |
| `/etc/fstab`: `/boot` with `fmask=0077,dmask=0077` | Not in the repo (disk UUIDs). Set by hand after a fresh install, or bootctl warns that the random-seed file is world-readable. |
| `/etc/fstab`: `@swap` subvolume on `/swap`, `/swap/swapfile` (4 GB, `pri=10`) | Not in the repo (disk UUIDs). For hibernation; created by hand (steps in `docs/setup-log.md`, step 7). Without it, suspend-then-hibernate (lid, idle, power menu) refuses to run. |
