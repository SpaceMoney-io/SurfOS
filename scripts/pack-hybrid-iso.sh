#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Pack localhost/surfos:latest into a hybrid installer ISO.
# The disc boots the image with the distribution's signed shim and kernel.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "pack-hybrid-iso.sh must run as root." >&2
    exit 1
fi

for tool in podman xorriso mksquashfs grub-mkimage truncate mkfs.vfat mmd mcopy python3; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "missing tool: $tool" >&2
        exit 1
    fi
done

mbr="/usr/lib/grub/i386-pc/boot_hybrid.img"
grub_lib="/usr/lib/grub/i386-pc"
if [[ ! -f "$mbr" || ! -d "$grub_lib" ]]; then
    echo "GRUB BIOS modules are missing." >&2
    exit 1
fi

stage="$root/out/iso-stage"
rm -rf "$stage"
mkdir -p "$stage/iso/LiveOS" "$stage/iso/images" "$stage/iso/boot/grub" "$stage/iso/EFI/BOOT"

echo "building the live initramfs"
podman run --rm --privileged --entrypoint /bin/bash \
    -v "$stage:/stage" \
    -v "$root/scripts/make-live-initrd.sh:/make-live-initrd.sh:ro" \
    localhost/surfos:latest /make-live-initrd.sh

cid="$(podman create localhost/surfos:latest)"
cleanup() {
    if [[ -n "${cid:-}" ]]; then
        podman umount "$cid" >/dev/null 2>&1 || true
        podman rm -f "$cid" >/dev/null 2>&1 || true
    fi
}
trap cleanup EXIT

mnt="$(podman mount "$cid")"
echo "compressing the live root"
mksquashfs "$mnt" "$stage/iso/LiveOS/squashfs.img" \
    -comp zstd -Xcompression-level 1 -noappend -processors 2 \
    -e proc sys dev run tmp mnt var/tmp
podman umount "$cid" >/dev/null
podman rm -f "$cid" >/dev/null
cid=""

cp -a "$stage/vmlinuz" "$stage/iso/images/vmlinuz"
cp -a "$stage/initrd.img" "$stage/iso/images/initrd.img"
cp -a "$stage/shimx64.efi" "$stage/iso/EFI/BOOT/BOOTX64.EFI"

live_opts="root=live:CDLABEL=SURFOS rd.live.image rd.live.overlay.overlayfs=1 rd.live.overlay.nouserconfirmprompt systemd.gpt_auto=0 systemd.unit=multi-user.target plymouth.enable=0 enforcing=0 console=tty0 console=ttyS0,115200 surfos.live"
cat > "$stage/iso/boot/grub/grub.cfg" <<EOF
search --label --set=root SURFOS
set timeout=5
set default=0
menuentry "Install SurfOS" {
  linux /images/vmlinuz ${live_opts}
  initrd /images/initrd.img
}
EOF

image_mods=(biosdisk iso9660 normal linux search search_fs_file configfile part_gpt part_msdos fat test echo cat reboot gzio)
if [[ -f "$grub_lib/search_label.mod" ]]; then
    image_mods+=(search_label)
fi
grub-mkimage -d "$grub_lib" -O i386-pc-eltorito \
    -o "$stage/iso/boot/grub/eltorito.img" -p /boot/grub \
    "${image_mods[@]}"

need=$(( $(stat -c %s "$stage/vmlinuz") + $(stat -c %s "$stage/initrd.img") + 16777216 ))
mb=$(( (need / 1048576) + 1 ))
if (( mb < 64 )); then
    mb=64
fi
truncate -s "${mb}M" "$stage/efi.img"
mkfs.vfat -F 32 -n ESPLIVE "$stage/efi.img" >/dev/null
export MTOOLS_SKIP_CHECK=1
mmd -i "$stage/efi.img" ::/EFI
mmd -i "$stage/efi.img" ::/EFI/BOOT
mmd -i "$stage/efi.img" ::/loader
mmd -i "$stage/efi.img" ::/loader/entries
mmd -i "$stage/efi.img" ::/images
mcopy -i "$stage/efi.img" "$stage/shimx64.efi" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$stage/efi.img" "$stage/systemd-bootx64.efi" ::/EFI/BOOT/grubx64.efi
if [[ -f "$stage/mmx64.efi" ]]; then
    mcopy -i "$stage/efi.img" "$stage/mmx64.efi" ::/EFI/BOOT/mmx64.efi
fi
mcopy -i "$stage/efi.img" "$stage/vmlinuz" ::/images/vmlinuz
mcopy -i "$stage/efi.img" "$stage/initrd.img" ::/images/initrd.img
printf 'default surfos\ntimeout 5\n' > "$stage/loader.conf"
printf 'title Install SurfOS\nlinux /images/vmlinuz\ninitrd /images/initrd.img\noptions %s\n' "$live_opts" > "$stage/surfos.conf"
mcopy -i "$stage/efi.img" "$stage/loader.conf" ::/loader/loader.conf
mcopy -i "$stage/efi.img" "$stage/surfos.conf" ::/loader/entries/surfos.conf

iso="$root/out/surfos.iso"
rm -f "$iso"
xorriso -as mkisofs \
    -iso-level 3 \
    -R -J -joliet-long \
    -volid SURFOS \
    -eltorito-boot boot/grub/eltorito.img \
    -no-emul-boot \
    -boot-load-size 4 \
    -boot-info-table \
    --grub2-boot-info \
    --grub2-mbr "$mbr" \
    -eltorito-catalog boot/grub/boot.cat \
    -append_partition 2 0xef "$stage/efi.img" \
    -eltorito-alt-boot \
    -e '--interval:appended_partition_2:all::' \
    -no-emul-boot \
    -isohybrid-gpt-basdat \
    -o "$iso" \
    "$stage/iso"

python3 - "$iso" <<'PY'
import sys
from pathlib import Path
iso = Path(sys.argv[1])
blob = iso.read_bytes()[: 32 * 1024 * 1024]
if blob[0x8001:0x8006] != b"CD001" and b"CD001" not in blob[:0x10000]:
    raise SystemExit("ISO 9660 header is missing")
if blob[510:512] != b"\x55\xaa":
    raise SystemExit("hybrid boot signature is missing")
if b"EFI" not in blob:
    raise SystemExit("EFI boot path is missing from the first 32 MiB")
print(f"iso: {iso} ({iso.stat().st_size} bytes)")
PY

if [[ -n "${SUDO_UID:-}" ]]; then
    chown "${SUDO_UID}:${SUDO_GID:-$SUDO_UID}" "$iso" || true
fi
rm -rf "$stage"
