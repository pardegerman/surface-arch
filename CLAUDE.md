# CLAUDE.md

Guidance for Claude Code (and anyone else) working in this repo.

## What this is

The complete setup of an Arch Linux + Hyprland install on a Surface Go
(1st gen): packages, `/etc` files, dotfiles and local packages. Two goals:

1. take a fresh Arch install to the working system with `./install.sh`
2. be the place where the setup is improved, step by step

`docs/setup-log.md` is the plan and history: read it first, and add to it
whenever something changes (what, and why).

`docs/deviations.md` lists everything that departs from plain Arch (local
packages, config workarounds). Keep it current. For system updates, use the
`system-update` skill (`.claude/skills/system-update/`): it checks pending
updates against that list before, and the system's health after.

## How changes flow

Never leave a change only on the live system: it must land in this repo.

| Kind | Edit | Apply |
|---|---|---|
| Dotfiles (`~/.config/...`) | `home/` (chezmoi source, see `.chezmoiroot`) | `chezmoi apply` (or edit live, then `chezmoi re-add`) |
| `/etc` files | `system/etc/` | `system/apply.sh` (needs sudo) |
| systemd units to enable | `system/services.txt`, `system/user-services.txt` | `system/apply.sh` |
| Packages | install them, then `scripts/save-packages.sh` | |
| Software not in repos/AUR | a PKGBUILD in `pkgbuilds/<name>/` | `makepkg -si` |

## Rules

- **Install software through pacman**: official repos, then the AUR (review
  the PKGBUILD first; quality varies), then a local PKGBUILD in `pkgbuilds/`.
  Never build into `~/.local` or load files by path.
- **Claude can't use sudo** (no password). Give the user the exact command to
  run in a terminal, then verify the result afterwards.
- **Check before applying**:
  - Hyprland configs: `Hyprland --verify-config --config FILE`
  - greetd: `greetd --config FILE` as a normal user parses the file and then
    stops at "Permission denied"; any other error is a config error
  - nftables: `unshare -rn nft -c -f FILE`
  - shell scripts: `bash -n`
- **greetd's config parser is not full TOML**: no trailing `# comments` on
  value lines (it once left the machine without a login screen).
- greetd only reads its config at start: logging out is not enough;
  `sudo systemctl restart greetd` from another TTY, or reboot.
- Hyprland uses the **Lua** config (`hyprland.lua`). The built-in screen needs
  a rule naming `eDP-1` (iio-hyprland's rotation rules merge into it).
- **The repo is public**: no passwords, Wi-Fi names, keys, hostnames or disk
  UUIDs.
- **The user commits and pushes**. Don't commit unless asked.
- Back up before overwriting live files; prefer small, verifiable steps.

## Machine facts

Surface Go (1st gen), Pentium 4415Y, 1800×1200 at scale 1.5, Swedish Type Cover,
touchscreen + pen. Stock `linux` kernel, systemd-boot, btrfs on eMMC
(`@`, `@home`, `@log`, `@pkg`, `@.snapshots`, `@swap` for the hibernation swapfile). iwd + systemd-networkd.
Login: greetd → regreet in a minimal Hyprland → uwsm-managed Hyprland session.
Snapshots: snapper + snap-pac (see `docs/recovery.md`).
Backup: restic to the NAS, LAN or Tailscale (see `docs/backup.md`).
