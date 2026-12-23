# Backup

The home folder is backed up daily with **restic** to a **rest-server**
container on the Unraid NAS. System config doesn't need it: it's in this repo.

- **Encrypted** on the Surface before it leaves; the NAS only sees ciphertext.
- **Append-only**: the Surface can add snapshots but not delete or overwrite
  them, so a stolen laptop, a bad script or ransomware can't wipe the
  backups. Old snapshots are pruned on the NAS.
- **Reachable at home and away**: the script tries the NAS's LAN address
  first, then its Tailscale address.
- **Runs itself**: `backup-home.timer` checks hourly and backs up when the last
  success is older than 20 hours (skipped below 25 % battery). Failures
  raise a notification; so does no backup for 3 days.

| File | What |
|---|---|
| `home/dot_config/restic/executable_backup-home.sh` | the backup script (`~/.config/restic/backup-home.sh`) |
| `home/dot_config/restic/excludes` | left out: caches, trash, build trees, Claude Code binaries |
| `home/dot_config/systemd/user/backup-home.{service,timer}` | hourly check |
| `~/.config/restic/env`, `~/.config/restic/password` | addresses and secrets: **not in the repo** |

## One-time setup: Unraid

1. **Share**: create a share, e.g. `backups` (`/mnt/user/backups`).
2. **Container** (Docker → Add Container, Advanced view):
   - Repository: `restic/rest-server`
   - Port: container `8000` → host `8000`
   - Path: container `/data` → host `/mnt/user/backups/restic`
   - Variable `OPTIONS` = `--append-only --private-repos`
   (`--private-repos`: each user can only reach the folder with their name.)
3. **User** for the Surface (Unraid terminal):
   ```sh
   docker exec -it rest-server create_user surface
   ```
   (use the container's name; it asks for a password: a long random one.)
   The repo URL is then `http://<nas>:8000/surface/`.
4. **Tailscale**: the NAS is already on the tailnet; note its Tailscale name
   (MagicDNS) or 100.x address, and its LAN address.

## One-time setup: Surface

```sh
sudo pacman -S restic tailscale pacman-contrib
~/dev/surface-arch/system/apply.sh        # enables tailscaled, timers
sudo tailscale up                         # log in once (opens a URL)
chezmoi apply                             # script, excludes, timer units
```

Secrets, not in the repo (the password file is the restic **encryption key**:
also keep a copy in a password manager; without it the backups can't be read):

```sh
install -m 600 /dev/null ~/.config/restic/password
openssl rand -base64 33 > ~/.config/restic/password
install -m 600 /dev/null ~/.config/restic/env
$EDITOR ~/.config/restic/env
```

```sh
BACKUP_URL_LAN=rest:http://<nas LAN address>:8000/surface/
BACKUP_URL_TAILNET=rest:http://<nas tailscale name>:8000/surface/
RESTIC_REST_USERNAME=surface
RESTIC_REST_PASSWORD=<the create_user password>
RESTIC_PASSWORD_FILE=$HOME/.config/restic/password
```

Create the repository and make the first backup:

```sh
~/.config/restic/backup-home.sh restic init
~/.config/restic/backup-home.sh --now
systemctl --user start backup-home.timer
```

On the home LAN the rest-server login travels as plain HTTP (the backup data
itself is encrypted either way); over Tailscale everything is encrypted.
The login only allows adding snapshots.

## Check that the NAS protects the backups

Do this after setting up or changing the container. A missing `OPTIONS`
variable doesn't show anywhere else: backups work, but the Surface can then
delete them.

- `docker logs <container>` on Unraid shows "Append only mode enabled" and
  "Private repositories enabled" at start.
- From the Surface, deleting a throwaway snapshot must fail:
  ```sh
  mkdir -p /tmp/t && date > /tmp/t/f
  ~/.config/restic/backup-home.sh restic backup /tmp/t --tag throwaway
  ~/.config/restic/backup-home.sh restic forget latest --tag throwaway   # must fail
  ~/.config/restic/backup-home.sh restic unlock
  ```
  (The throwaway snapshot stays until the NAS prunes it.)

## Pruning (on the NAS)

The Surface can't delete, so old snapshots are thinned out on the NAS. Give
the NAS its own restic key, so its access can be revoked separately:

```sh
~/.config/restic/backup-home.sh restic key add     # on the Surface: type a new password for the NAS
```

Put that password in `/boot/config/restic-surface.pass` on the NAS
(`chmod 600`), and add a monthly script with the User Scripts plugin. It asks
Docker where the rest-server keeps `/data`, so it doesn't depend on how the
container's path was mapped:

```sh
#!/bin/bash
# Monthly prune of the Surface's restic repo (docs/backup.md, surface-arch repo).
set -e
container=restic-rest-server            # the name on Unraid's Docker tab
data=$(docker inspect "$container" \
  --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Source}}{{end}}{{end}}')
repo="$data/surface"
[ -f "$repo/config" ] || { echo "No restic repo at $repo"; exit 1; }
echo "Repo: $repo"

run() {
  docker run --rm \
    -v "$repo":/repo \
    -v /boot/config/restic-surface.pass:/pass:ro \
    -e RESTIC_REPOSITORY=/repo -e RESTIC_PASSWORD_FILE=/pass \
    restic/restic "$@"
}
run forget --keep-daily 7 --keep-weekly 5 --keep-monthly 12 --prune
run check
```

If it fails: "No restic repo at …" means the container name or its `/data`
mapping differs; "wrong password or no key found" means the `.pass` file
doesn't match the key added with `restic key add` (one line, password only).

## Everyday use

```sh
~/.config/restic/backup-home.sh --now                 # back up right away
~/.config/restic/backup-home.sh restic snapshots      # list snapshots
journalctl --user -u backup-home                      # what the last runs did
systemctl --user list-timers backup-home.timer        # next check
```

## Restore

One file or folder, from the latest snapshot, into a scratch folder:

```sh
~/.config/restic/backup-home.sh restic restore latest \
    --include /home/$USER/obsidian --target /tmp/restore
```

Browse a snapshot like a folder:

```sh
mkdir -p /tmp/restic && ~/.config/restic/backup-home.sh restic mount /tmp/restic
```

**After a lost or wiped Surface**: install Arch and run `./install.sh` from
this repo, then set up Tailscale and `~/.config/restic/env` as above, with the
password from the password manager, and restore everything:

```sh
~/.config/restic/backup-home.sh restic restore latest --target /
```
