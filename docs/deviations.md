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
| `hyprgrass` | Hyprland plugin, built against one exact Hyprland version; hard dependency `hyprland=0.57.2` | `hyprland` | A Hyprland update is refused while hyprgrass is installed. Find the hyprgrass commit for the new version in its `hyprpm.toml` (`commit_pins`), update `_hyprland`/`_commit`, then: `sudo pacman -R hyprgrass`, `sudo pacman -Syu`, `makepkg -sri`, log out and in. No pin yet: hold Hyprland or run without gestures for a while. Same Hyprland version, only repackaged (e.g. 0.57.2-5 → -6): pacman accepts it, but if hyprgraphics, hyprutils, aquamarine, hyprcursor or hyprlang changed major.minor the old build won't load; after `-Syu`, `makepkg -Cfsri`, log out and in (preflight says when). |
| `gruvbox-gtk-theme` | AUR's `-git` package pulls in gtk2 for a GTK 2 engine we don't need; pinned to one upstream commit | (none) | Optional: move `_commit`/`pkgver` to a newer upstream commit now and then. |
| `libcamera`, `libcamera-ipa`, `libcamera-tools` (0.7.2-4.2) | 1) upstream fix b7a4bfe (IPU3 abort that crashed WirePlumber), in libcamera 0.8.0; 2) **local** patch advertising the full output range for video streams (PipeWire was capped at 720p), not upstream | `libcamera` | When Arch ships 0.8.x, pacman replaces the local package (4.x sorts below 0.8). Fix 1 comes with it; patch 2 does **not**: check whether 0.8.x still caps video at 720p (`ipu3.cpp`, `kViewfinderSize` in the VideoRecording case). If yes, rebase the local package on Arch's 0.8.x PKGBUILD with only patch 2 and add `libcamera` to `IgnorePkg` until it's built; if no, delete `pkgbuilds/libcamera`. |
| `quick-popups` | Our own program: the bar's pop-ups in Rust + GTK4 (the Python version in `hypr/scripts/` is a fallback for now) | `gtk4`, `gtk4-layer-shell`; `rust` to build | Normally nothing: GTK4 keeps its ABI within 4.x. If it stops starting or looks wrong after a GTK update, rebuild (`makepkg -sri`). |
| `plymouth-theme-surface-stripes` | Boot splash matching the desktop: the wallpaper's stripes and Arch logo on black, Plymouth's spinner. Plymouth only loads themes from `/usr/share/plymouth/themes`, so it's a package. Built from `gruvbox-wallpaper` (AUR, recoloured at build time) and Plymouth's `spinner` theme files | `plymouth`, `gruvbox-wallpaper` | After a plymouth update that changes the spinner theme or two-step, rebuild (`makepkg -sri`) and `sudo mkinitcpio -P`. Splash still shows at boot. |

## Configuration workarounds

These survive updates, but an update can make them wrong or unnecessary.

| Where | What / why | Watch | Check after updating |
|---|---|---|---|
| `home/dot_config/hypr/hyprpaper.conf` | hyprpaper ≥ 0.8 block syntax (`wallpaper { … }`); old lines are silently ignored | `hyprpaper` | Wallpaper shows; `journalctl --user -u hyprpaper` has no "no target". |
| `home/run_onchange_after_wallpaper.sh` | hyprpaper can't load the wallpaper SVG, so it's rendered to PNG | `hyprpaper`, `hyprgraphics`, `gruvbox-wallpaper` | Wallpaper shows. If hyprpaper loads the SVG directly one day, this can go. |
| `home/dot_config/hypr/hyprland.lua` | Lua config; named `eDP-1` monitor rule for iio-hyprland rotation | `hyprland` | `Hyprland --verify-config --config ~/.config/hypr/hyprland.lua` |
| `system/etc/greetd/*.toml` | greetd's parser isn't full TOML: no trailing `# comments` | `greetd` | `greetd --config /etc/greetd/config.toml` as a normal user stops at "Permission denied", nothing else |
| `system/etc/greetd/greeter.sh` + `system/etc/profile.d/uwsm-silent.sh` | Quiet hand-over login → desktop: the script clears tty1 and hides its cursor before and after the login Hyprland, and sends its log to the journal (`journalctl -t greeter`); `UWSM_SILENT_START=2` keeps uwsm's start messages off the console | `greetd`, `hyprland`, `uwsm` | Login screen appears after boot; no text between login and desktop. If the login screen fails: Ctrl+Alt+F2, log in, `journalctl -t greeter -b`. |
| `system/etc/plymouth/plymouthd.conf` + `plymouth-quit.service.d/retain-splash.conf` | Theme `surface-stripes` (local package above); not `bgrt`, which would show the red "Secure Boot off" bar that the Surface firmware bakes into its logo image. The drop-in keeps the last splash frame until the login screen draws | `plymouth` | Splash during boot and hibernate resume; `systemctl cat plymouth-quit` still shows `--retain-splash` as the last ExecStart. After a plymouth update the initramfs is rebuilt by its hook. |
| `system/etc/greetd/regreet.css` | Desktop colours, black behind the card (like the splash, so hand-overs don't flash); fields shrunk with margins because regreet hard-codes 45 px rows | `greetd-regreet`, `gruvbox-gtk-theme` | `regreet --demo -l /tmp/regreet.log` looks right (fields 35 px, yellow Login) |
| `system/etc/greetd/hyprland-greeter.lua` | Minimal Hyprland for the login screen | `hyprland` | `Hyprland --verify-config --config /etc/greetd/hyprland-greeter.lua` |
| same file, `GDK_DEBUG=no-portals` | regreet would start xdg-desktop-portal-hyprland, which segfaults when the greeter's Hyprland exits after login (a core dump every boot) | `xdg-desktop-portal-hyprland`, `gtk4` | No `xdg-desktop-portal-hyprland` core dump from user `greeter` after a reboot (`coredumpctl list`). If the portal gets fixed upstream, the line can go. |
| `system/etc/firefox/policies/policies.json` | PipeWire cameras on (off upstream); default camera size 1280x720 | `firefox` | `about:policies` active; cameras listed in a camera test page |
| `system/etc/bluetooth/main.conf` | `AutoEnable=false`: Bluetooth stays off at boot (the tray's off doesn't survive a reboot); on from the tray for earbuds | `bluez` | A bluez update leaves `main.conf.pacnew`: merge it, keep `AutoEnable=false`. After a reboot, `bluetoothctl show` says `Powered: no`. |
| `system/etc/libcamera/ipa/ipu3/{ov5693,ov8865}.yaml` | Higher auto-exposure target; libcamera has no tuning for these sensors | `libcamera` | Files still load (no "not found … falling back to uncalibrated.yaml" in `journalctl --user -u wireplumber`). If upstream ever ships real tuning for these sensors, compare and probably drop ours. |
| `system/etc/nftables.conf` + `nftables.service.d/override.conf` | Arch's unit lacks RemainAfterExit/reload/stop | `nftables` | `systemctl status nftables`; `sudo nft list ruleset` |
| `system/etc/systemd/system/typecover-resume.service` | The Type Cover sometimes wakes half-working (kernel: `hid-multitouch … usb_submit_urb(ctrl) failed`, `usbhid 1-7:1.3: suspend error -5`): touchpad in basic mouse mode (jumpy, no three-finger tap), or after hibernate no keys at all. After every resume `usbhid` is restarted (unbind/bind) on each cover interface: keyboard, media keys, touchpad | `linux` | After sleeps and hibernates the keyboard works and a three-finger tap pastes. If the kernel errors stop appearing after resumes for a long time (`journalctl -k \| grep -E 'usb_submit_urb\|suspend error'`), try without the service. Not a re-authorize of the whole USB device: that left the touchpad dead until re-attached. |
| snapper `/boot` backup hooks | `/boot` (FAT) isn't in snapshots; hooks rsync it to `/.bootbackup` around kernel changes | `linux`, `systemd` | `/.bootbackup` updated after a kernel update |

## Not from a repo, on purpose

| What | Note |
|---|---|
| Claude Code in `~/.local/bin` | Its own installer, self-updating. Not pacman's business. |
| `/etc/fstab`: `/boot` with `fmask=0077,dmask=0077` | Not in the repo (disk UUIDs). Set by hand after a fresh install, or bootctl warns that the random-seed file is world-readable. |
| `/boot/loader/entries/*_linux.conf`: `quiet splash fbcon=nodefer vt.global_cursor_default=0` on the `options` line; `/boot/loader/loader.conf`: `timeout 0` | Not in the repo (`/boot`, disk UUIDs). Boot splash (Plymouth), the console taking over the screen at once (`fbcon=nodefer`: otherwise the firmware picture with the red Secure Boot bar comes back whenever nothing owns the screen), no blinking cursor on the black console (`vt.global_cursor_default=0`; on a text login, `setterm --cursor on` brings it back), and no boot menu; hold Space while starting for the menu, whose fallback entry boots with all messages. Set by hand after a fresh install: `sudo sh -c "sed -i '/^options/ s/\$/ quiet splash fbcon=nodefer vt.global_cursor_default=0/' /boot/loader/entries/*_linux.conf"` (the glob needs root), `timeout 0` in `loader.conf`, then `sudo mkinitcpio -P`. |
| `/etc/fstab`: `@swap` subvolume on `/swap`, `/swap/swapfile` (4 GB, `pri=10`) | Not in the repo (disk UUIDs). For hibernation; created by hand (steps in `docs/setup-log.md`, step 7). Without it, suspend-then-hibernate (lid, idle, power menu) refuses to run. |
