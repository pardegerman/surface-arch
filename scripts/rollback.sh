#!/usr/bin/env bash
# Roll the system (subvolume @) back to a snapper snapshot, from the running system.
#
#   sudo scripts/rollback.sh <number>      # numbers: snapper list
#
# The boot entries mount the subvolume named "@" (rootflags=subvol=@), so
# `snapper rollback` doesn't apply here. Instead this script:
#   1. renames the current @ to @.broken-<date> (kept, so nothing is lost)
#   2. creates a new, writable @ from the snapshot
#   3. puts the snapshot's kernel + initramfs (from /.bootbackup) back on /boot,
#      so the kernel matches the modules in the restored system
# Then reboot. /home, /var/log and the package cache are separate subvolumes
# and are not touched. If the system doesn't boot at all, see docs/recovery.md.
set -euo pipefail

die() { echo "error: $*" >&2; exit 1; }

[[ $EUID -eq 0 ]] || die "run with sudo"
[[ $# -eq 1 && $1 =~ ^[0-9]+$ ]] || die "usage: sudo $0 <snapshot-number>   (see: snapper list)"
num=$1

[[ $(findmnt -no FSROOT /) == /@ ]] || die "/ is not the subvolume @; this script is for the normal running system"
dev=$(findmnt -no SOURCE / | sed 's/\[.*//')

top=$(mktemp -d)
mount -o subvolid=5 "$dev" "$top"
trap 'umount "$top" && rmdir "$top"' EXIT

snap="$top/@.snapshots/$num/snapshot"
[[ -d $snap ]] || die "snapshot $num not found (looked in @.snapshots/$num/snapshot)"

echo "Snapshot $num:"
snapper -c root list | awk -F'|' -v n="$num" 'NR<=2 || $1+0==n'
echo
echo "Kernel modules now:      $(ls /usr/lib/modules | tr '\n' ' ')"
echo "Kernel modules snapshot: $(ls "$snap/usr/lib/modules" | tr '\n' ' ')"
if [[ -f $snap/.bootbackup/vmlinuz-linux ]]; then
    echo "The snapshot has a copy of /boot: its kernel will be restored too."
else
    echo "WARNING: the snapshot has no /boot copy (taken before the backup hook existed)."
    echo "         If the kernel versions above differ, run 'sudo pacman -S linux' after rebooting."
fi
echo
read -rp "Roll back / to snapshot $num and keep the current system as @.broken? [y/N] " ans
[[ $ans == [yY]* ]] || { echo "Cancelled."; exit 0; }

stamp=$(date +%Y%m%d-%H%M%S)
mv "$top/@" "$top/@.broken-$stamp"
btrfs subvolume snapshot "$snap" "$top/@"

if [[ -f $top/@/.bootbackup/vmlinuz-linux ]]; then
    # only the kernel, initramfs and microcode: leave the bootloader itself alone
    for f in "$top"/@/.bootbackup/{vmlinuz-*,initramfs-*.img,*-ucode.img}; do
        [[ -e $f ]] && cp -v "$f" /boot/
    done
fi
sync

cat <<EOF

Done. Reboot now (don't install or change anything before rebooting: until then
you are still running the old system, now named @.broken-$stamp).

When the restored system works, delete the old one to free space:
  sudo mount -o subvolid=5 $dev /mnt
  sudo btrfs subvolume list -o /mnt/@.broken-$stamp   # nested subvolumes go first
  sudo btrfs subvolume delete /mnt/@.broken-$stamp
  sudo umount /mnt
EOF
