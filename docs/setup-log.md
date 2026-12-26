# Setup log

Hardware: Surface Go (1st gen), Pentium 4415Y, 1800×1200 screen at scale 1.5,
Swedish Type Cover, touchscreen + pen. Stock `linux` kernel, btrfs, greetd →
regreet (in a minimal Hyprland) → uwsm → Hyprland (Lua config,
`~/.config/hypr/hyprland.lua`). Network: iwd + systemd-networkd.

## Plan

1. **Basics** ✅
2. **Tablet** ✅
3. **linux-surface kernel**: looked at, skipped (everything works on stock `linux`)
4. **Protection**: snapper + snap-pac, firewall, this repo ✅
5. **Look and feel**: GTK/Qt themes, cursor, touch-friendly waybar ✅ (Gruvbox)
6. **Maintenance and backup**: package cache, btrfs scrub, home backup to the NAS ✅
7. **Battery and power**: hibernation, lid, sleep mode, power use ✅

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

## 2. Tablet (2026-12-20) ✅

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
  launcher, 3-finger long-press + drag = move window. Tested on the device:
  all work well.

## 3. linux-surface kernel (2026-12-21): skipped

linux-surface's own feature matrix marks every Surface Go (1st gen) feature
as working, none of them needing their kernel; their Surface Go page says it
"works well without any special kernels". Checked on stock `linux` 7.3.9:

- Cameras (the reason for this step) work: ipu3-cio2 finds ov5693 (front),
  ov8865 (back, dw9719 focus) and ov7251 (IR); libcamera lists the front and
  back cameras, and `cam` captures 30 fps from both. Colours are a bit off
  (front slightly purple, back yellow-green): that's libcamera's tuning, not
  the kernel. `pipewire-libcamera` makes PipeWire offer them to apps as
  "Built-in Front/Back Camera".
- Firefox: upstream ships `media.webrtc.camera.allow-pipewire` off (Fedora
  turns it on, Arch doesn't), so Firefox only looked for plain V4L2 webcams
  and found none. `system/etc/firefox/policies/policies.json` sets it to true
  as a default (still changeable in about:config). The same policy sets
  `media.navigator.video.default_width/height` to 1280x720: Firefox's
  "adaptive" default (0) gives sites that don't ask for a size 640x480, the
  dark, soft binned mode. At 720p and up the picture is good (same in qcam).
- Through PipeWire the cameras offer at most 1280x720: PipeWire's libcamera
  source hard-codes the VideoRecording role, and libcamera's IPU3 handler
  advertises that role only up to 1280x720 (`kViewfinderSize`), though the
  ImgU can do more (qcam shows 1920x1080 fine). Local patch
  `libcamera-ipu3-video-full-range.patch` (libcamera 0.7.2-4.2) advertises the
  full output range for video roles, default still 720p. Not upstream: when
  Arch ships 0.8.x, check whether it's still needed before letting it go.
  Tested on both cameras: every advertised size streams with `cam` (front
  ~28-30 fps throughout; back ~30 fps up to 1536x864, ~15 fps above), and
  through PipeWire (GStreamer), including bursts of size changes 0.1 s apart.
- Known quirk, accepted: webcamtests' "Detecting the maximum supported
  resolution" probe freezes the front camera in Firefox (the stream stays
  "running" with no frames; the test ends at 1280x720, 0 FPS). The back
  camera completes (15 FPS at 3200x1800). Pages that ask for one size work
  at every size, so it's in Firefox's handling of that probe. To dig in
  later: `MOZ_LOG=CamerasParent:5,VideoEngine:5,MediaManager:4`.
- libcamera 0.7.2 crashed WirePlumber when Firefox opened a camera: the IPU3
  pipeline aborts on `std::clamp` (lo > hi) for some resolutions, e.g. 640x360
  on the ov5693. Fixed upstream in b7a4bfe (libcamera 0.8.0, 2026-11-01);
  Arch is still on 0.7.2 (flagged out of date). Local package
  `pkgbuilds/libcamera`: Arch's 0.7.2 PKGBUILD plus that patch, trimmed to
  libcamera, -ipa and -tools with only the ipu3 and uvcvideo pipelines.
  pkgrel 4.x, so Arch's 0.8.0 replaces it on a normal upgrade.
- Picture quality: libcamera has no tuning file for ov5693/ov8865 (falls back
  to `uncalibrated.yaml`, also in 0.8.0), whose auto-exposure target (0.16)
  left the picture dark (~40/255 mean luma in a dim room).
  `system/etc/libcamera/ipa/ipu3/{ov5693,ov8865}.yaml` are the same file with
  `relativeLuminanceTarget: 0.5` (0.4 measured ~85-90; 0.5 a bit brighter,
  some risk of clipped highlights in bright light). libcamera reads
  `/etc/libcamera/ipa/ipu3/<sensor>.yaml` before the fallback. The back camera
  at 640x480 stays dark: that sensor mode runs at ~94 fps, so exposure time is
  capped; at 720p (30 fps) it's fine. Colour is still the generic tuning.
- In Firefox both cameras deliver frames (front ~30 fps, back 50+), but sites
  such as webcamtests show "fps = 0": PipeWire's libcamera source puts no
  framerate in its format, so the track's `frameRate` setting is 0. Cosmetic.
- Expect: usable at 720p in good light. Dark, soft and tinted at 640x480 (a
  binned, high-fps sensor mode, which is what pages that don't ask for a size
  get) and in dim light. No colour calibration (CCM) or lens tuning exists for
  these sensors upstream, so that's the current limit.
- Battery, suspend (s2idle and deep), Wi-Fi (ath10k), touch, pen: already fine.
- Their kernel would add Secure Boot signing (not used here) and a Wi-Fi
  firmware workaround for older firmware (not needed). Performance modes are
  unsupported on this model either way.
- Lag: their Arch package rebuilds Arch's own kernel tags, so point releases
  follow within days (it was even ahead: 7.3.10 vs Arch's 7.3.9); new major
  versions can take longer while patches are rebased.
- Warning from their wiki, whatever the kernel: on the 64 GB eMMC model don't
  install UEFI firmware 1.0.34.0 ("No Bootable Device").

## 4. Protection (2026-12-20) ✅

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
- Repo pushed to GitHub (public).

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

## Quiet boot (2026-12-25)

The boot went: Windows logo, red "Secure Boot off" bar, systemd-boot menu,
three rounds of console text (efifb, then the Intel driver's mode with
the big console font, then systemd), login screen, text again, desktop.

- **Plymouth** (`plymouth`, extra): hook after `udev` in `mkinitcpio.conf`,
  `quiet splash` on the boot entry. It also covers hibernate resume.
- Theme: `bgrt` was tried first: the Surface firmware's BGRT "logo" is its
  whole 1800x1200 screen, including the red Secure Boot bar, so the bar
  stayed through the boot. Then `spinner` (black, spinner, Arch logo at
  the bottom), which looked empty. Now **`surface-stripes`**, a local
  package (`pkgbuilds/plymouth-theme-surface-stripes`): the desktop
  wallpaper's Gruvbox stripes and Arch logo, scaled like the wallpaper,
  on **black** instead of Gruvbox grey, with Plymouth's spinner below.
  Black because of the black moments around it.
- The login screen is black too (regreet window, greeter Hyprland's
  background); the card keeps Gruvbox bg0. Splash, gaps and login screen
  are all black now, so the hand-overs hardly show.
- `plymouth-quit.service.d/retain-splash.conf`: the last splash frame
  stays until the login screen draws (greetd already waits for
  `plymouth-quit-wait`).
- No boot menu: `timeout 0` in `loader.conf`; hold **Space** while
  starting for the menu (fallback entry: no splash, all messages; needed
  for snapshot rollback, see `docs/recovery.md`).
- Text between login and desktop: the login Hyprland logged to tty1, and
  that text stayed visible when it exited; then uwsm printed its start
  messages. `greetd/greeter.sh` sends the Hyprland log to the journal
  (`journalctl -t greeter`); `profile.d/uwsm-silent.sh` sets
  `UWSM_SILENT_START=2` (greetd sources `/etc/profile` for the session).
- The firmware picture with the red bar flashed before and after the login
  screen: the kernel's console uses deferred takeover
  (`FRAMEBUFFER_CONSOLE_DEFERRED_TAKEOVER=y`) and keeps showing the
  inherited firmware framebuffer until something is written to the
  console. Clearing tty1 from `greeter.sh` didn't help: escape codes alone
  don't count, only printed characters end the takeover, and the picture
  also came back in the moment after Plymouth quit, before the greeter
  started. `fbcon=nodefer` on the kernel command line makes the console
  take over at boot, so every gap is black; `vt.global_cursor_default=0`
  hides the cursor that then blinked in the corner (text logins have no
  cursor either; `setterm --cursor on` brings it back there).
  `greeter.sh` still clears tty1 and hides its cursor.
- The boot entry and `loader.conf` live in `/boot`: not in the repo, set by
  hand (`docs/deviations.md`).
- Left: the red bar itself, which only Secure Boot removes.

## Type Cover after resume (2026-12-25)

After the sleep/hibernate tests the touchpad felt jumpier and the
three-finger tap (middle click, paste) stopped working. Not a setting: the
kernel log had `hid-multitouch 0003:045E:096F…: usb_submit_urb(ctrl)
failed: -1` at those wake-ups (2 of 7). On resume the driver must switch
the cover back to precision touchpad mode; when that control transfer
fails, the cover stays in its basic mouse mode. Re-attaching the cover
fixes it.

First try: re-authorizing the cover's USB device after resume (a software
re-plug). The devices came back, but the touchpad sent nothing until the
cover was physically re-attached. Restarting only the touchpad driver
(`hid-multitouch` unbind/bind) did revive it, so
`typecover-resume.service` (system, in `services.txt`) does that after
every resume.

Next day (2026-12-26): after a long suspend-then-hibernate the keyboard
gave no keys at the lock screen (a close-and-open sleep cycle fixed it).
Entering hibernate, the cover's touchpad interface failed to suspend
(`usbhid 1-7:1.3: suspend error -5`); on resume the USB controller had
lost power and reset the cover, and the keyboard interface stayed silent
while only the touchpad got restarted. The service now restarts `usbhid`
on every cover interface (1-7:1.0 to 1.3: keyboard, media keys,
touchpad), tested by hand first: all came back, touchpad in precision
mode.

Same evening: that cure was worse than the fault. Restarting every
interface took the keyboard away for 2-4 s after each wake-up, and in 3 of 6
the cover hung and came back by itself only after 5-14 s, with the lock
screen waiting for a password. Before, unlocking took 3-7 s. Now
`/etc/typecover-resume.sh` repairs only what is broken: a key press within
10 s of waking shows that the keyboard works, and it is left alone; without
one it is restarted, in case it is the silent kind. The touchpad is
restarted only if the kernel logged its error, and after unlocking.

Same day: hypridle's `hyprctl dispatch dpms on/off` had never worked
with the Lua config (Hyprland reads the argument as Lua: `')' expected
near 'on'`), so the screen was never switched off when idle. Now
`hyprctl dispatch 'hl.dsp.dpms({action = "off"})'`, as in Hyprland's own
example hypridle.conf.

## NAS shares (2026-12-26)

Shares of the Unraid NAS as folders under `/mnt/nas`, set up by
`scripts/nas-shares.sh` (see `docs/nas.md`). systemd automounts over SMB
rather than browsing in Thunar (gvfs): they work in every program, and need
no keyring for the password. By the Tailscale name, so one address works
everywhere; SMB only answered on the home network, which is a setting on the
NAS. Soft mounts that disconnect when idle, so a NAS out of reach doesn't
hang programs or keep the Surface from sleeping.

## Bar pop-ups: sound, Wi-Fi, Bluetooth, battery, calendar, power, updates (2026-12-25)

The rofi menus for Wi-Fi (below) and a first sound menu felt clumsy on the
touchscreen: lists of rows with sub-menus, no sliders or switches.
Ready-made apps (pwvucontrol, iwgtk, swaync's panel) were too busy for the
small screen or off-theme. The bar's sound, Wi-Fi and battery icons and
the clock now open small pop-ups of our own: GTK3 + gtk-layer-shell (already installed
for waybar), centred, in the rofi menus' look (dark card, 2px yellow
border, title bar). Each closes on Escape, when another window takes
focus, or on a second tap of its icon.

- **One resident program**, `hypr/scripts/popups.py`, as the user service
  `quick-popups.service`. It is not enabled: D-Bus starts it on the first
  tap (`~/.local/share/dbus-1/services/org.surfacearch.Popups.service`).
  The icons call `busctl --user call org.surfacearch.Popups
  /org/surfacearch/Popups org.surfacearch.Popups Toggle s sound|wifi|bluetooth|battery|calendar|power|updates`.
  Starting Python + GTK took ~0.5 s per tap as separate programs; now only
  the first tap after login waits (~0.9 s), later ones answer in ~20 ms.
  Cost: ~75 MB resident. After changing the pop-up code:
  `systemctl --user restart quick-popups`.
- Hover tooltips are off on the bar (sound, Wi-Fi, battery, clock,
  updates): on the touchscreen there is no pointer leaving the icon, so a
  tooltip stayed stuck under the bar after a tap. The pop-ups (and the
  update window) show the same and more. The clock's tap-for-date
  (`format-alt`) gave way to the calendar.
- `popup_common.py`: the shared frame, style, and a slider that follows
  changes made elsewhere while open (volume, mute and brightness keys):
  the sound pop-up listens to `pactl subscribe`, the battery pop-up reads
  the backlight's sysfs value every 0.3 s. Timers stop when a pop-up
  closes.
- **Sound** (`popup_sound.py`, pactl): mute button + volume
  slider + percentage, one button per usable output (speakers, headphones
  when plugged in, Bluetooth earbuds when connected; switching also moves
  what's playing), microphone switch, "Sound settings…" (pavucontrol).
  Right-click on the icon still toggles mute, scrolling changes volume.
- **Wi-Fi** (`popup_wifi.py`, replaces `wifi-menu.py`; the iwd D-Bus
  code, portal check and cleanup moved to `wifi_iwd.py`): on/off
  switch in the title bar, networks in range as rows (six visible, the
  rest scroll; tags connected/saved/open/enterprise). Tapping a network
  that needs a password opens a password field in place, with the
  on-screen keyboard when the Type Cover is off. The connected network
  has Sign-in page / Disconnect / Forget. A new network asks "Join
  automatically next time?" inside the pop-up. "Saved networks…" shows
  each with Auto-join / Keep / Forget. The captive-portal check runs
  detached after connecting (notification, login page in Firefox), and
  `wifi-cleanup.timer` now runs `wifi_iwd.py --cleanup`. Hidden
  networks are no longer offered (rare; `iwctl` on right-click does it).
- **Battery** (`popup_battery.py`, tapping the battery icon,
  which did nothing before): charge and state from UPower, time left or to
  full, power draw in W (updates every 10 s); a screen brightness slider
  (brightnessctl, which logind allows for the logged-in user; 5 % minimum,
  so it never goes black), until now only reachable by keyboard keys; power
  mode buttons Saver / Balanced / Fast (power-profiles-daemon, which
  remembers the choice across reboots).
- **Bluetooth** (`popup_bluetooth.py`, BlueZ over D-Bus): waybar's own
  `bluetooth` module after Wi-Fi (grey when off, battery % when earbuds
  report it) replaces blueman's tray icon; the applet is hidden by a
  `~/.config/autostart/blueman.desktop` with `Hidden=true` (blueman stays
  installed). The switch lifts or sets the rfkill block and powers the
  adapter, as blueman did (logind gives the user `/dev/rfkill`); the
  boot default stays off (`AutoEnable=false`) and the reminder is
  unchanged. "My devices": tap to connect/disconnect, battery level, a
  forget button. "Add a device…": 20 s search, named devices by signal;
  tapping one pairs (a NoInputNoOutput agent only for that attempt, the
  "just works" pairing earbuds use), trusts and connects it.
- **Power** (`popup_power.py`, the bar's power button; replaces the rofi
  `power-menu.sh`): six big buttons. Lock, Sleep (suspend-then-hibernate)
  and Hibernate (new) act at once. Log out (`uwsm stop`), Restart and
  Shut down turn red with "Tap again" and act only on a second tap within
  3 s, so a stray touch can't close everything. Sleep and Hibernate lock
  first and wait 1.5 s before sleeping, so the lock screen is fully drawn
  (the machine freezes as soon as the session is locked, and the frame on
  screen stays while the image is written). Hibernate also writes
  "Hibernating… saving your session" to `$XDG_RUNTIME_DIR/lock-status`,
  shown by a hyprlock label and removed by hypridle's `after_sleep_cmd`.
  With the Type Cover off (no lock screen) a full-screen "Hibernating…"
  is shown instead, closing on logind's wake-up signal. The buttons take
  no keyboard focus, so Enter can't trigger one.
- No hover highlight on pop-up buttons: on the touchscreen the pointer
  stays where the last tap was, so that button looked selected.
- Hyprland's built-in anime/logo wallpaper flashed on restart/shutdown
  (hyprpaper stops before Hyprland): `force_default_wallpaper = 0`,
  `disable_hyprland_logo = true`, background Gruvbox bg0.
- Waking from sleep showed the session for a moment before the lock
  screen: the machine slept before hyprlock had drawn. hypridle now holds
  sleep until the session is locked (`inhibit_sleep = 3`; its auto mode
  only detects a bare `hyprlock` lock_cmd, ours is `lock-if-cover.sh`),
  and hyprlock's fade-in is off. With the Type Cover off nothing locks, so
  sleep waits logind's 5 s maximum delay.
- **Updates** (`popup_updates.py`, the update icon; 2026-12-26): what
  `updates.sh` last found, which it now also writes as data to
  `~/.cache/updates-data.json`. Needs-care items first (orange), a pending
  kernel restart with a Restart button (second tap within 3 s), the
  updates with old → new (watched packages yellow, AUR marked), "Update
  with Claude" (kitty in the repo, `claude "update the system"`) and
  "Update in terminal" (the old window, `update-check.sh`: preflight and
  the do-it-yourself path), "Checked … ago" with "Check now" (re-runs
  `updates.sh`, then signals waybar).
- **Closing** (2026-12-26): a pop-up used to close when it lost keyboard
  focus. With `follow_mouse`, just moving the mouse over another window
  took the focus and closed it (touch never showed this). Now each pop-up
  is a transparent layer over the screen below the bar, as rofi does, with
  the card in the middle: a tap or click outside the card closes it, as do
  Escape and the bar icon; the bar stays usable. While the Wi-Fi pop-up shows the
  on-screen keyboard, which sits on a lower layer, only the card takes
  input, so the keyboard can be used.
- **Calendar** (`popup_calendar.py`, tapping the clock; replaces the
  calendar tooltip): month grid with ISO week numbers, Monday first, today
  in yellow, weekends dimmer; ‹ › change month, tapping the month name goes
  back to today; "Today: weekday date, week N" below.

### Rust version, trial (2026-12-26)

The pop-ups rewritten in Rust + GTK4 (the Rust bindings for GTK3 are no
longer maintained): `pkgbuilds/quick-popups`, source in its `app/`, one file
per pop-up. Behind the bar since 2026-12-26. The Python files stay in
`hypr/scripts/` for a while as a fallback; to go back, restore `ExecStart`
in `quick-popups.service` and `wifi-cleanup.service`:
`/usr/bin/python3 %h/.config/hypr/scripts/popups.py`, and `wifi_iwd.py
--cleanup` in the same folder. After changing the Rust code: `makepkg -fsi`,
then `systemctl --user restart quick-popups`.

- Same look, and the same D-Bus interface, so waybar needs no change. To try
  a new version next to the installed one: `quick-popups --bus-name
  org.surfacearch.PopupsTrial`, then `busctl --user call
  org.surfacearch.PopupsTrial /org/surfacearch/Popups
  org.surfacearch.Popups Toggle s battery`.
- Opens faster where Python waited for other programs one by one: battery
  0.6 → ~0.15 s (`powerprofilesctl` is itself a Python script; now D-Bus),
  sound 0.85 → ~0.3 s (pactl calls run at the same time), Wi-Fi 0.65 →
  ~0.25 s (iwd's whole state in one call). The others were fast already.
- Apps opened from a pop-up (mixer, terminal, browser) get their own systemd
  scope, so restarting the service no longer closes them.
- `quick-popups wifi-cleanup` replaces `wifi_iwd.py --cleanup`. It stops if
  the keep list can't be read, rather than forgetting kept networks. The
  internet check after connecting runs inside the program, with curl.
- **Hibernating** (0.3.0): the message now stands over a blurred, darkened
  picture of the desktop (`busy.rs`: a small `grim` screenshot, blurred in
  the program), with or without the Type Cover. It used to be a line on the
  lock screen, which then showed both while saving and on waking. The
  session still locks before sleeping, underneath: a layer rule in
  `hyprland.lua` (`above_lock`) keeps the message on top, and on waking it
  goes away and leaves the plain lock screen. `lock-status`, its label in
  `hyprlock.conf` and the clean-up in `hypridle.conf` are gone.
  The saved picture of the screen includes the message, so it is back for a
  moment on waking: it reads "Saving or restoring your session", true both
  times, and 0.3.1 removes it as soon as the clock has jumped (logind's
  signal came 1.8 s later).
- GTK draws on the CPU (`GSK_RENDERER=cairo`, set by the program unless
  already set): with GTK4's default renderer the first pop-up took ~1 s and
  memory was twice as high (135 against 65 MB resident).

## Wi-Fi menu (2026-12-25)

Tapping the bar's Wi-Fi icon opened `iwctl` in a terminal. For frequent
hotel/airport networks it now opens a rofi menu
(`hypr/scripts/wifi-menu.py`, iwd over D-Bus as iwctl does; the `wheel`
group may use it). Right-click still opens `iwctl`.

- Networks in range by signal: the 7 strongest (the screen fits ~12
  touch-sized rows), the rest under "More networks". Tags: connected,
  saved, open, enterprise.
- Connect: password prompt in rofi (an iwd agent registered for the
  attempt; asks again on a wrong password). Hidden networks by name.
  Enterprise (802.1X) networks need a provisioning file: not handled.
- Captive portals: after connecting it probes
  `http://detectportal.firefox.com/success.txt`; a redirect or other answer
  opens the login page in a new Firefox window. "Open sign-in page" in the
  connected network's menu reopens it.
- New networks ask "Join automatically next time?" (iwd's AutoConnect).
- Saved networks: sorted by last use, per network auto-join on/off, Keep,
  Forget. `wifi-cleanup.timer` forgets networks unused for 30 days except
  kept ones (`~/.config/wifi-menu/keep`, names only, not in the repo) and
  the connected one, with a notification listing them.
- rofi (all menus): touch drags moved the selection against the finger.
  rofi 2.1 turns a drag into scroll steps; a negative `touch-scroll-step`
  is ignored, so `ml-row-up`/`ml-row-down` are swapped in `config.rasi`
  (the touchpad then scrolls the same way, which suits it too). The
  `-mesg` line got rofi's default blue-green: `textbox` now uses the
  theme's grey.

## Update indicator (2026-12-25)

- Waybar `custom/updates` (after the keyboard button): hidden when there is
  nothing to do; icon + count when updates wait; orange when one needs care
  first (hyprland vs the hyprgrass pin, libcamera replacing the local
  build); a restart icon when a new kernel is installed but not running.
  Tooltip lists the updates, marking packages from
  `.claude/skills/system-update/watched-packages.txt` (now shared with
  preflight). Click opens a "System update" kitty window
  (`hypr/scripts/update-check.sh`): preflight, then **What next** with
  [c] update with Claude (`claude "update the system"` in the repo, which
  loads the system-update skill), [u] update directly (pacman -Syu, yay
  -Sua, postflight; hidden when hyprland/libcamera need care first), [q].
- Checks every 3 h with `checkupdates` (pacman-contrib: own copy of the
  sync databases, no root) and `yay -Qua`; keeps the last result when
  offline. `pacman.d/hooks/zz-waybar-updates.hook` refreshes it (signal 8)
  after every transaction.
- `~/.bashrc` now in the repo (`home/dot_bashrc`), replacing the ML4W one:
  that ran fastfetch in every terminal (pushing preflight's output off
  screen in the indicator's window), aliased a removed ML4W AppImage and
  printed "Start Hyprland with command Hyprland" on TTYs (greetd starts it).
  Kept: the prompt and `~/.local/bin` on PATH.
- First update through the indicator ([c], 12:26): systemd 263, snapper,
  uwsm and 9 more; all post-reboot checks passed. Found on the way:
  - `/.bootbackup` is root-only too (rsync copies /boot's 0700 modes), so
    postflight now checks in pacman.log that the backup hook ran after the
    last kernel change instead of comparing file times.
  - No backup for 37 h: the Surface hibernated overnight, and on waking the
    timer ran before Wi-Fi was back ("NAS not reachable"). backup-home.sh
    now retries for about a minute before giving up.
  - `claude --continue` resumes the most recent conversation in the folder,
    which need not be the update one: use `claude --resume` to pick it.
- Bluetooth came back on after the reboot: the tray's off only powers the
  adapter down for the session, and BlueZ's `AutoEnable=true` turns it on
  at boot. `system/etc/bluetooth/main.conf` now has `AutoEnable=false`.
- Two 1Password tray icons: its own "Start at login" setting writes
  `~/.config/autostart/com.onepassword.OnePassword.desktop` (run by uwsm,
  like blueman's), on top of the `hyprland.lua` line. Dropped the line;
  the autostart entry is now in the repo (`private_autostart/`).
- Blue Bluetooth-off tray icon: the tray draws at 20 px × 1.5 = 30 px;
  Gruvbox-Plus has the grey `blueman-disabled` only at 16–24 px (panel)
  plus a blue 48 px one (status), and GTK picked the 48. The "on" icon has
  no 48 px version, so it stayed grey. Override in
  `~/.local/share/icons/Gruvbox-Plus-Dark/status/48/blueman-disabled.svg`
  (the theme's grey 24 px design), via chezmoi.

## 7. Battery and power (2026-12-24)

Before: s2idle suspend after 15 min idle and on lid close (~1.5 %/h asleep,
so a tablet left in a bag was empty after ~2½ days); no hibernation (zram
only); UPower's critical action fell back to power-off; ~4.9 W idle with
the screen on.

- **Suspend-then-hibernate** everywhere (lid on battery and charger,
  hypridle after 15 min, power menu): sleeps, then after 1 h asleep
  (`systemd/sleep.conf.d/hibernate.conf`) or on low battery writes memory
  to disk and powers off. `logind.conf.d/lid.conf`.
- **Swapfile** on its own subvolume, because btrfs can't snapshot a
  subvolume with an active swapfile (and `@` is snapshotted). By hand:
  ```sh
  dev=$(findmnt -no SOURCE / | sed 's/\[.*//'); uuid=$(findmnt -no UUID /)
  sudo mount -o subvolid=5 "$dev" /mnt && sudo btrfs subvolume create /mnt/@swap && sudo umount /mnt
  sudo mkdir /swap
  # fstab: UUID=$uuid /swap btrfs subvol=/@swap,noatime 0 0
  #        /swap/swapfile none swap defaults,pri=10 0 0
  sudo mount /swap && sudo btrfs filesystem mkswapfile --size 4g --uuid clear /swap/swapfile && sudo swapon -a
  ```
  `pri=10` is below zram's 100: normal swapping stays in RAM.
- **Resume** needs no kernel parameter: mkinitcpio's `resume` hook (added
  after `block`) runs systemd-hibernate-resume, which finds the image via
  the `HibernateLocation` EFI variable systemd writes when hibernating.
  Tested: 1.4 GB image, windows restored.
- **UPower** critical action (2 %) is Hibernate (`UPower.conf.d/critical.conf`).
- **Sleep mode: kept `s2idle`.** Measured 30 min each on battery (charge
  counter, RTC wake): `s2idle` 30 mA = 0.23 W ≈ 1.0 %/h; `deep` 20 mA =
  0.15 W ≈ 0.6 %/h. With hibernation after 1 h, the difference is at most
  ~0.3 % per sleep. `deep` also cuts the Type Cover's power: its backlight
  (cover firmware, no LED in sysfs) comes back off. Same after hibernate:
  one press of the backlight key (F1) turns it on again.
- **Awake power**: ~3.4–3.6 W idle with the screen on (6–7 h from full).
  `power-saver` vs `balanced` saved ~0.1 W, brightness 20 % vs 70 % ~0.2 W
  (both within noise). powertop: cores 95–98 % in C10, package 40 % in
  PC8/PC9, GPU 99.6 % RC6, ASPM L1.2 on Wi-Fi and card reader, Wi-Fi power
  save on: nothing big left. Applied (`sysctl.d/90-powersave.conf`): NMI
  watchdog off, dirty write-back every 15 s. Not applied: Type Cover USB
  autosuspend (drops keystrokes), sensor hub runtime PM (rotation), Wi-Fi
  runtime PM (ath10k doesn't support it), powertop's EPP/EPB hints (less
  thrifty; power-profiles-daemon owns them).
- **Bluetooth** off by default (nothing paired; blueman-tray woke the CPU
  ~10×/s while it was on). systemd-rfkill keeps the state across boots; the
  tray turns it on for earbuds. `bt-reminder.timer` (every 10 min, script in
  `hypr/scripts/bt-reminder.sh`) notifies when it has been on for 30 min with
  nothing connected, then hourly; tapping turns it off. For that, dunst's
  left click now runs a notification's default action (`do_action,
  close_current`); notifications without one still just close.

## 6. Maintenance and backup (2026-12-23)

- `paccache.timer` (pacman-contrib): weekly, keeps the last 3 versions of
  each package (the cache was 4.3 GB on a 58 GB eMMC).
- `btrfs-scrub@-.timer`: monthly checksum check of the whole filesystem
  (all subvolumes are on it), so a failing eMMC shows up early.
- No `fstrim.timer`: every btrfs mount already has `discard=async`.
- Home backup: restic to a rest-server container on the Unraid NAS,
  append-only (the Surface can't delete backups), pruned on the NAS. The
  script tries the LAN address, then Tailscale. Hourly timer, backs up when
  the last success is 20+ h old; notifies on failure or 3 days without a
  backup. Secrets and NAS addresses in `~/.config/restic/`, not in the repo.
  Details and restore: `docs/backup.md`. Postflight checks the backup age.
- Tailscale installed for reaching the NAS when away (outgoing only; the
  firewall still drops new incoming connections).
- First backup: 377 MB, 6141 files, 15 s over the LAN; restore test
  identical; a backup over Tailscale works too.
- The first container came up without `OPTIONS` (only authentication was
  on): a test `restic forget` from the Surface deleted a snapshot. Fixed on
  the NAS; the delete now fails. The test is in `docs/backup.md`.
- Pruning: monthly User Script on Unraid with its own restic key; it asks
  Docker where the container's `/data` is (here `/mnt/user/backups`, not the
  `…/restic` the doc first assumed, so a hard-coded path pointed at an empty
  folder). First run: forget/prune and `check` clean.
- 1Password (AUR `1password`, maintained by 1Password, signed tarball) for
  the restic key and the rest-server login; starts in the tray at login.

## Updates (2026-12-23)

- `docs/deviations.md`: one list of everything that departs from plain Arch
  (local packages, config workarounds), with why, what to watch and what to do.
- Skill `system-update` (`.claude/skills/system-update/`) for `pacman -Syu`:
  `scripts/preflight.sh` lists pending repo/AUR updates without root (private
  copy of the sync databases, like checkupdates) and flags the ones touching
  a deviation (Hyprland vs the hyprgrass pin, libcamera replacing the local
  build, watched packages), plus .pacnew files, /etc drift and a pending
  reboot. `scripts/postflight.sh` checks afterwards: local builds still in
  place, configs validate, services, wallpaper, cameras (both offered, tuning
  loaded, sizes above 720p), core dumps, .pacnew, boot backup.
- pacman's download sandbox (Landlock) can't start inside Claude Code's
  shell; preflight retries its throwaway sync with `--disable-sandbox`.
- First update with it: 35 packages (kernel 7.3.10, systemd 262.3, Firefox
  162.0.2). Old .pacnew files settled: kept our `locale.gen` (en_US.UTF-8) and
  `mkinitcpio.conf` (btrfs module/binary, udev hooks; the new default moves
  to systemd hooks), took the new `fortran.conf` and tpm2-tss profiles
  (never edited). `mkinitcpio.conf` and `locale.gen` were only on the live
  system: now in `system/etc/`.
- Greeter: `GDK_DEBUG=no-portals` in `hyprland-greeter.lua`. regreet started
  xdg-desktop-portal-hyprland as user `greeter`, and it segfaulted in exit()
  when the greeter's Hyprland quit after login: a core dump on every boot,
  which postflight flagged each time. The login screen needs no portals.
- `/boot` mounted `fmask=0077,dmask=0077` (was 0022): bootctl warned that
  `/boot` and its random-seed file were world-readable. fstab stays out of
  the repo (disk UUIDs).

## Sideload audit (2026-12-20)

Nothing outside pacman in /usr, /opt, /usr/local. Unowned files are generated
(caches, keyring, ldconfig links such as libvsscript.so) or ours (tracked here).
Exceptions: Claude Code in `~/.local/bin` (its own installer, self-updating);
ML4W sources in `~/ml4w` and `~/Downloads/hyprland-starter`. Mirror list added
to `system/etc/pacman.d/`.

## Cleanup (2026-12-20)

- Removed unused ML4W leftovers: `~/.config/hypr/hyprland.conf` and `conf/`,
  the sources in `~/ml4w` and `~/Downloads/hyprland-starter`, and the old
  `.bak` files in `~/.config/hypr`. Backup (not in the repo):
  `~/backups/ml4w-leftovers-2026-12-20.tar.zst`.

## 5. Look and feel (2026-12-20) ✅

One palette everywhere: Gruvbox dark (bg `#282828`, fg `#ebdbb2`, accent
yellow `#d79921` / orange `#d65d0e`). Fonts: Fira Sans, FiraCode Nerd Font Mono.

- GTK: `Gruvbox-Dark` from a local package, `pkgbuilds/gruvbox-gtk-theme`.
  The AUR's `gruvbox-gtk-theme-git` depends on `gtk-engine-murrine` (GTK 2),
  which needs `gtk2`, no longer in the official repos; we have no GTK 2 apps.
  The local package is pinned to one upstream commit and builds only dark +
  light. GTK 3 logs a harmless `border-spacing` warning from the theme's CSS.
- Icons `gruvbox-plus-icon-theme` (AUR), cursor `capitaine-cursors`.
- On Wayland GTK reads gsettings, not `settings.ini`: chezmoi's
  `run_onchange_after_gsettings.sh` sets theme, icons, cursor, fonts and
  `prefer-dark`; `gtk-3.0`/`gtk-4.0/settings.ini` are a fallback.
  `XCURSOR_THEME` is set in `hyprland.lua` (takes effect at next login).
- Qt: not themed, there are no Qt apps. Revisit (kvantum +
  `kvantum-theme-gruvbox-git`) if one shows up.
- waybar rewritten: top, 40 px high, one config file, three islands:
  workspaces (left), bare clock (centre), and one `group/status` pill on the
  right (readouts | buttons, with a short divider drawn as a background line,
  since margins on it made the bar grow to 54 px). Workspaces 1-5,
  clock (centre), volume, Wi-Fi (tap → `iwctl` in kitty), battery,
  keyboard toggle, tray, power. Dropped cpu/memory/mpd, the ML4W quicklinks
  and the launcher button. Icons are Material Design glyphs from FiraCode
  Nerd Font in a Pango span (fixed size and baseline); Font Awesome 7's
  glyphs overflow their width, which collapsed the icon/text gap and put the
  keyboard icon off-centre.
- Launcher (rofi): `Super+Space` (new), `Super+R`, or swipe in from the left
  edge. rofi merges its built-in theme under ours, so every row state needs
  an explicit text colour (unselected rows were dark-on-dark).
- Power menu: `~/.config/hypr/scripts/power-menu.sh` (rofi). Replaced wlogout,
  which ML4W had sideloaded (not from a repo) and whose "Exit" ran
  `killall -9 Hyprland` instead of `uwsm stop`. Lock goes through
  `loginctl lock-session`, so it only locks with the Type Cover attached.
- kitty, rofi (bigger rows, icons, yellow match highlight), dunst, hyprlock, Hyprland borders: Gruvbox.
- Wallpaper: Gruvbox stripes from `gruvbox-wallpaper` (AUR, four SVGs), the
  centred variant so it survives rotation. hyprpaper can't load that SVG, so
  chezmoi's `run_onchange_after_wallpaper.sh` renders it with rsvg-convert to
  `~/.local/share/wallpapers/gruvbox-stripes.png` (3200x1800: no upscaling in
  landscape or portrait).
- hyprpaper had never shown a wallpaper, not even ML4W's: since 0.8 it wants
  a `wallpaper { monitor = ... path = ... }` block and silently ignores the old
  `preload =` / `wallpaper = ,path` lines ("Monitor eDP-1 has no target"); what
  showed was Hyprland's default background.
- Lock screen and login screen: plain Gruvbox background, no wallpaper.
  Lock screen password field: 10 px corners like the rest, no placeholder,
  Fira Sans (it had no font set and fell back to the default sans).
- Login screen: regreet uses the same theme, icons, cursor and font
  (`regreet.toml`); the greeter Hyprland sets the cursor too.
  `regreet.css` brings the colours in line with the desktop (the GTK theme
  uses `#1d2021` and a teal accent) and makes the fields 35 px: regreet
  hard-codes 45 px rows, so the CSS shrinks the fields with a vertical margin.
  Test without logging out: `regreet --demo -l /tmp/regreet.log -s FILE`.
- Removed the last ML4W configs (`~/.config/ml4w`, `ml4w-hyprland-settings`,
  `wlogout`) and alacritty (ML4W's terminal; kitty is ours). Backups (not in
  the repo) in `~/backups/`.
- `system/apply.sh` now refuses to run as root: it calls sudo itself, and
  under sudo the `systemctl --user` step fails.
