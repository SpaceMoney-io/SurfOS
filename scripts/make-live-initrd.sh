#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run inside the SurfOS image. Writes a live initramfs and the signed
# boot files to /stage.
set -euo pipefail

kver="$(ls /usr/lib/modules)"
kver="${kver%%$'\n'*}"
if [[ -z "$kver" || ! -f "/usr/lib/modules/${kver}/vmlinuz" ]]; then
    echo "the image has no kernel" >&2
    exit 1
fi

dracut --force --no-hostonly --add dmsquash-live \
    --add-drivers "squashfs iso9660 overlay loop virtio_blk virtio_scsi virtio_pci sd_mod sr_mod" \
    --kver "$kver" /stage/initrd.img
cp -a "/usr/lib/modules/${kver}/vmlinuz" /stage/vmlinuz

copy_named() {
    local name="$1" dest="$2" path
    path="$(find /usr /boot -name "$name" -type f -print -quit)"
    if [[ -z "$path" ]]; then
        echo "missing ${name}" >&2
        exit 1
    fi
    cp -a "$path" "$dest"
}

copy_named shimx64.efi /stage/shimx64.efi
copy_named systemd-bootx64.efi /stage/systemd-bootx64.efi
mm="$(find /usr /boot -name mmx64.efi -type f -print -quit || true)"
if [[ -n "$mm" ]]; then
    cp -a "$mm" /stage/mmx64.efi
fi
