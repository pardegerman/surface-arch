# Recovery

## How snapshots work here

- `snap-pac` takes a snapper snapshot of `/` (subvolume `@`) before and after
  every pacman/yay transaction. `snapper list` shows them (no sudo needed).
- No hourly snapshots; number cleanup keeps the 20 newest (`snapper-cleanup.timer`).
- Not in snapshots: `/home` (`@home`), `/var/log` (`@log`), the package cache
  (`@pkg`) and `/boot` (a FAT partition). Before and after every kernel change a
  pacman hook copies `/boot` into `/.bootbackup`, so each snapshot holds the
  kernel that matches its modules.

## Get one file back

```sh
snapper list
snapper -c root status 41..42              # what a transaction changed
sudo cp /.snapshots/41/snapshot/etc/foo /etc/foo
sudo snapper -c root undochange 41..42 /etc/foo   # or let snapper do it
```

## An update broke things, but the system still boots

```sh
snapper list                               # find the "pre" snapshot of the bad update
sudo ~/dev/surface-arch/scripts/rollback.sh <number>
reboot
```

The broken system is kept as `@.broken-<date>`; the script prints how to delete
it afterwards. After rolling back, the updated packages are gone again: hold
off on `pacman -Syu` until the problem is fixed upstream, or skip the bad package
with `--ignore <pkg>`.

## The system doesn't boot

1. Try the `Arch Linux (linux-fallback)` entry in the boot menu (press Space
   while booting if the menu doesn't show).
2. Otherwise boot the Arch install USB and do by hand what `rollback.sh` does:

```sh
mount -o subvolid=5 /dev/mmcblk0p2 /mnt
ls /mnt/@.snapshots/                       # cat /mnt/@.snapshots/N/info.xml for details
mv /mnt/@ /mnt/@.broken
btrfs subvolume snapshot /mnt/@.snapshots/N/snapshot /mnt/@
mount /dev/mmcblk0p1 /mnt/@/boot           # the EFI/boot partition
cp /mnt/@/.bootbackup/{vmlinuz-linux,initramfs-linux*.img,intel-ucode.img} /mnt/@/boot/
umount /mnt/@/boot /mnt
reboot
```

(Check the device names with `lsblk -f` first: the btrfs partition is
`mmcblk0p2`, the FAT boot partition `mmcblk0p1` on this machine.)
