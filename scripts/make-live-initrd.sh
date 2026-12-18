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

# Shim loads grubx64.efi and checks its signature. gcdx64.efi is the CD-only
# image; using it as the second stage page-faults the Secure Boot firmware.
signed_efi() {
    local name="$1" path
    local candidates=(
        "/boot/efi/EFI/fedora/${name}"
        "/boot/efi/EFI/BOOT/${name}"
        "/usr/share/shim/${name}"
        "/usr/share/shim/x64/${name}"
        "/usr/lib/shim/${name}"
        "/usr/lib/grub/x86_64-efi/${name}"
    )
    for path in "${candidates[@]}"; do
        if [[ -f "$path" ]]; then
            printf '%s\n' "$path"
            return 0
        fi
    done
    find /usr /boot -name "$name" -type f -print -quit
}

copy_signed() {
    local name="$1" dest="$2" path
    path="$(signed_efi "$name")"
    if [[ -z "$path" || ! -f "$path" ]]; then
        echo "missing signed ${name}" >&2
        exit 1
    fi
    echo "boot file ${name} from ${path}"
    cp -a "$path" "$dest"
}

copy_signed shimx64.efi /stage/shimx64.efi
copy_signed grubx64.efi /stage/grubx64.efi
if mm="$(signed_efi mmx64.efi)" && [[ -n "$mm" && -f "$mm" ]]; then
    cp -a "$mm" /stage/mmx64.efi
fi
