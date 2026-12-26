# surface-arch

My Arch Linux + Hyprland setup for a Microsoft Surface Go (1st gen): packages,
system configuration and dotfiles, so the machine can be rebuilt from scratch.

## Layout

| Path | What |
|---|---|
| `home/` | Dotfiles, managed by [chezmoi](https://www.chezmoi.io/) (`.chezmoiroot` points here) |
| `packages/pacman.txt` | Explicitly installed official packages |
| `packages/aur.txt` | AUR packages (installed with yay) |
| `pkgbuilds/` | Local packages built with `makepkg`, so pacman owns every installed file |
| `system/etc/` | Files copied into `/etc` |
| `system/services.txt`, `user-services.txt` | systemd units to enable |
| `install.sh` | Bootstrap a fresh install from all of the above |
| `scripts/save-packages.sh` | Refresh the package lists from the running system |
| `docs/setup-log.md` | What has been done, why, and what's next |
| `docs/nas.md` | Shares of the NAS under `/mnt/nas` (`scripts/nas-shares.sh`) |
| `docs/recovery.md` | Snapshots, rollback, recovering an unbootable system |
| `CLAUDE.md` | How to work in this repo (read by Claude Code; useful for humans too) |

## Rebuilding a machine

### 1. Base install (archinstall)

This repo starts where archinstall ends. It expects:

- **btrfs** with the subvolumes `@` (/), `@home`, `@log` (/var/log),
  `@pkg` (/var/cache/pacman/pkg) and `@.snapshots` (/.snapshots):
  archinstall's default btrfs layout. snapper and `scripts/rollback.sh` rely on it.
- **systemd-boot**, kernel `linux`, booting `rootflags=subvol=@`
- a user in the `wheel` group with sudo, plus `git` and `base-devel`
- network working (archinstall's iwd + systemd-networkd profile)

### 2. This repo

```sh
git clone https://github.com/pardegerman/surface-arch.git ~/dev/surface-arch
cd ~/dev/surface-arch
./install.sh                 # or only some steps: ./install.sh packages aur
```

Steps: `packages` → `yay` → `aur` → `local` → `system` → `dotfiles`.
Each step skips what is already done, and asks before overwriting files.
Then reboot: you should get the graphical login. Pick
"Hyprland (uwsm-managed)" once; it is remembered.

### Known gaps

- **Wallpapers** are not in the repo: `hyprpaper.conf` and `hyprlock.conf`
  point at `~/.config/ml4w/wallpapers/`, left over from ML4W dotfiles.
- **waybar** includes `~/.config/ml4w/settings/waybar-quicklinks.json` and
  calls ML4W scripts that don't exist.

Both are to be replaced (step 5 in `docs/setup-log.md`).

## Day-to-day

Configs live in this repo; chezmoi copies them into `~`.

```sh
chezmoi edit ~/.config/hypr/hyprland.lua   # edit the repo copy, then:
chezmoi apply                              # write it to ~/.config
# or edit ~/.config/... directly, then pull the change into the repo:
chezmoi re-add
chezmoi diff                               # what differs between repo and ~
chezmoi add ~/.config/foo                  # start tracking a new file
```

After installing or removing packages: `scripts/save-packages.sh`, then commit.

System files: edit under `system/etc/`, then `system/apply.sh`.

## Local packages

| Package | Why local |
|---|---|
| `hyprgrass` | Touchscreen gestures. Plugins must match the exact Hyprland version; the AUR package pulls in `hyprland-git`. Pinned to Hyprland 0.57.2: see the PKGBUILD header for how to rebuild after a Hyprland update. |

## License

[MIT](LICENSE), except the patches in `pkgbuilds/libcamera/`, which follow
libcamera's own license.
