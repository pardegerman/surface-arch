---
name: system-update
description: Safely update this Arch Linux Surface Go (pacman -Syu plus AUR) while protecting its local deviations from plain Arch — locally built packages (hyprgrass pinned to a Hyprland version, a patched libcamera, a pinned GTK theme) and config workarounds (hyprpaper syntax, greetd parser, Firefox camera policy, libcamera tuning). Use this whenever the user wants to update, upgrade or "-Syu" the system, asks whether it's safe to update, mentions pending updates, a new Hyprland/libcamera/kernel/Firefox version, a .pacnew file, or something that broke after an update — even if they don't say "skill".
---

# System update with local deviations

This machine is mostly plain Arch, but a few things are local on purpose, and
an ordinary `pacman -Syu` can trip over them or quietly undo them. The list of
deviations, with why each exists and how to check it, is
`docs/deviations.md` in the repo: read it at the start of every update, since
it changes as workarounds come and go.

The waybar update indicator (`home/dot_config/hypr/scripts/executable_updates.sh`)
shows the same flags in the bar: orange for hyprland/libcamera, a dot in its
tooltip for packages in `watched-packages.txt` (this skill's folder; preflight
reads it too). When a new workaround is added to `docs/deviations.md`, add
its package to that file.

Claude can't use sudo here. Run the read-only checks yourself; give the user
the exact commands that need root, and verify the result afterwards.

## 1. Before updating

1. Run `scripts/preflight.sh` (in this skill's folder). It syncs a private copy
   of the package databases (no root needed), lists pending repo and AUR
   updates, and flags the ones that touch a deviation, plus `.pacnew` files,
   `/etc` drift from the repo, uncommitted repo changes and a pending reboot.
2. Check Arch news for manual interventions since the last upgrade: the date of
   the last `starting full system upgrade` line in `/var/log/pacman.log`, against
   https://archlinux.org/feeds/news/ . Mention any news item that applies to an
   installed package; skip the rest.
3. Resolve flagged items **before** the user upgrades (details in "Special
   cases" below). The two that block or silently regress:
   - **hyprland** update: pacman refuses it while hyprgrass is pinned to the old
     version. Rebuild hyprgrass for the new version first, or hold hyprland.
   - **libcamera** from the repos: replaces the local package and drops the
     local full-range patch. Decide first.
4. If the repo has uncommitted changes, point it out: a clean, committed repo
   is the reference if something needs rolling back.

Summarise for the user: how many updates, what's flagged and what you suggest,
then the commands to run.

## 2. The update (the user runs it)

```sh
sudo pacman -Syu          # snap-pac takes a pre/post snapshot automatically
yay -Sua                  # AUR packages only
```

Local packages in `pkgbuilds/` are never touched by these; they change only
when their PKGBUILD changes (`cd pkgbuilds/<name> && makepkg -sri`).
Note the time the update started; postflight uses it.

## 3. After updating

1. Run `scripts/postflight.sh "<start time>"`, e.g. `postflight.sh "14:05"`.
   It checks the local packages are still the local builds, configs still pass
   their validators (Hyprland, greetd), no failed units, the desktop
   workarounds still work (wallpaper, both cameras, tuning loaded, sizes above
   720p), core dumps, `.pacnew` files, `/etc` drift and the boot backup.
2. Fix what it flags, using the matching row in `docs/deviations.md`.
3. `.pacnew` files: show `diff -u FILE FILE.pacnew` and propose a merge. If the
   file is one this repo manages (`system/etc/…`), merge into the repo copy and
   have the user run `system/apply.sh` (as their user, not with sudo). Otherwise
   give the user the exact `sudo` commands. Don't leave them lying around.
4. Kernel, systemd or Hyprland updated: ask the user to reboot (or log out and
   in for Hyprland), then run postflight again with the same start time. Some
   things only show after a restart: greetd reads its config at start, and
   Hyprland plugins load at start.
5. Record: run `scripts/save-packages.sh` (repo root) if packages were added or
   removed. If a deviation was added, changed or dropped, update
   `docs/deviations.md` and add a dated entry to `docs/setup-log.md` (what and
   why). An ordinary update with nothing special needs no log entry.

## Special cases

**Hyprland update.** The hyprgrass PKGBUILD has `_hyprland=` and `_commit=`.
Preflight looks up hyprgrass's `hyprpm.toml` for a pin matching the new
version. If there is one: set `_hyprland`/`_commit` (bump `pkgver` if the
hyprgrass VERSION changed). The plugin can only be built against the new
Hyprland, and the installed plugin blocks the new Hyprland, so the order is:

```sh
sudo pacman -R hyprgrass                      # gestures off for a moment
sudo pacman -Syu                              # Hyprland updates with the rest
cd ~/dev/surface-arch/pkgbuilds/hyprgrass && makepkg -sri
```

then log out and in (the plugin loads at Hyprland start; both configs load it
with `pcall`, so Hyprland runs fine without it). If there is no pin yet: offer
to hold Hyprland (`sudo pacman -Syu --ignore hyprland`) or run without
hyprgrass until one appears. The greeter's Hyprland loads the same plugin.

**libcamera 0.8.x arrives in the repos.** The upstream crash fix (b7a4bfe) is in
0.8.0, so that part of the local package is no longer needed. The full-range
patch is local: check whether 0.8.x still caps the VideoRecording role at
1280x720 (`src/libcamera/pipeline/ipu3/ipu3.cpp`, `kViewfinderSize` in the
Viewfinder/VideoRecording case). Still capped: rebase `pkgbuilds/libcamera` on
Arch's 0.8.x PKGBUILD with only that patch (pkgrel `.1` above Arch's) and hold
`libcamera` until it's built. Not capped: let the repo version replace it and
delete `pkgbuilds/libcamera`. Afterwards check the cameras in Firefox at
1920x1080 and that the tuning files still load.

**Kernel.** The snapper hooks back up `/boot` to `/.bootbackup` around kernel
changes (`/boot` is FAT, not in snapshots). Postflight checks it's current.
Reboot to run the new kernel.

**greetd / regreet.** greetd's parser isn't full TOML (no trailing comments).
After a regreet update, `regreet --demo -l /tmp/regreet.log` shows the login
screen in a window without logging out; compare against `regreet.css`.

**Firefox.** The policy in `/etc/firefox/policies/policies.json` survives
updates. If cameras disappear from Firefox, check `about:policies` and whether
the pref names changed.

**hyprpaper.** Its config syntax changed once silently (old lines ignored, "no
target" in its log). Postflight catches a repeat.

## If something is badly broken

Snapshots: every pacman transaction has a pre/post pair (`snapper list`).
Rollback is `scripts/rollback.sh` in the repo, explained in
`docs/recovery.md`; read that before suggesting a rollback, and let the user
decide. For one bad package, downgrading from `/var/cache/pacman/pkg` with
`sudo pacman -U` is usually smaller than a rollback.
