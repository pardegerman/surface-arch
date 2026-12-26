# NAS shares

Shares of the Unraid NAS as ordinary folders, `/mnt/nas/SHARE`, over SMB.
They connect when something opens them and disconnect after 5 idle minutes.
The NAS is addressed by its Tailscale name (`nas`), so the same folders work
at home and away, encrypted. At home Tailscale connects directly.

## On the NAS

SMB must also listen on the Tailscale interface; by default it may only
answer on the home network:

1. **Settings → Network Settings → Interface Extra → Include listening
   interfaces**: add `tailscale1`, Apply. If it is listed already, remove it,
   Apply, add it again, Apply.
2. If SMB still doesn't answer, restart Tailscale on the NAS (Settings →
   Tailscale). Some versions need that after a reboot, too.
3. **Users**: use an ordinary Unraid user (not root) that has read or
   read/write access to the shares. It must have a password (Users → the
   user): without one the login fails with STATUS_ACCOUNT_DISABLED (in
   `journalctl -k`). "Public" shares may also open without a login (leave
   the name empty).

Check from the Surface: `timeout 5 bash -c '</dev/tcp/nas/445' && echo open`

## On the Surface

```sh
scripts/nas-shares.sh media documents "My files"   # exactly these shares
scripts/nas-shares.sh --login                      # after a password change
scripts/nas-shares.sh --remove                     # remove all of it
```

It installs `cifs-utils`, asks for the NAS login once, and writes a marked
block in `/etc/fstab` (the old one is kept as `/etc/fstab.before-nas`). Not in the
repo: the share names, and the login in `/etc/nas-credentials` (root only).

- Out of reach, opening a share gives an error after at most ~20 s.
- Anyone using the unlocked Surface can open the shares: no password is asked.
- The home backup doesn't include them (`--one-file-system`).
