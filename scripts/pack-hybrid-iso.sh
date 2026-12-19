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

echo "saving the bootc image archive"
podman save --format oci-archive -o "$stage/iso/images/surfos.oci" localhost/surfos:latest
podman rmi localhost/surfos:latest >/dev/null || true

cp -a "$stage/vmlinuz" "$stage/iso/images/vmlinuz"
cp -a "$stage/initrd.img" "$stage/iso/images/initrd.img"
cp -a "$stage/shimx64.efi" "$stage/iso/EFI/BOOT/BOOTX64.EFI"

live_opts="root=live:CDLABEL=SURFOS rd.live.image rd.live.overlay.overlayfs=1 rd.live.overlay.nouserconfirmprompt systemd.gpt_auto=0 systemd.unit=multi-user.target plymouth.enable=0 enforcing=0 audit=1 console=ttyS0,115200 console=tty0 surfos.live"
# BIOS GRUB uses linux/initrd. The signed EFI GRUB must use linuxefi so the
# Secure Boot firmware can hand the signed kernel a clean memory map.
cat > "$stage/grub-bios.cfg" <<EOF
serial --speed=115200 --unit=0 --word=8 --parity=no --stop=1
terminal_input serial console
terminal_output serial console
search --label --set=root SURFOS
set timeout=15
set default=0
menuentry "Install SurfOS" {
  linux /images/vmlinuz ${live_opts}
  initrd /images/initrd.img
}
EOF
cat > "$stage/grub.cfg" <<EOF
search --label --set=root SURFOS
set timeout=15
set default=0
menuentry "Install SurfOS" {
  linuxefi /images/vmlinuz ${live_opts}
  initrdefi /images/initrd.img
}
EOF
cp -a "$stage/grub-bios.cfg" "$stage/iso/boot/grub/grub.cfg"
mkdir -p "$stage/iso/EFI/fedora"
cp -a "$stage/grub.cfg" "$stage/iso/EFI/BOOT/grub.cfg"
cp -a "$stage/grub.cfg" "$stage/iso/EFI/fedora/grub.cfg"

image_mods=(biosdisk iso9660 normal linux search search_fs_file configfile part_gpt part_msdos fat test echo cat reboot gzio serial terminal)
if [[ -f "$grub_lib/search_label.mod" ]]; then
    image_mods+=(search_label)
fi
grub-mkimage -d "$grub_lib" -O i386-pc-eltorito \
    -o "$stage/iso/boot/grub/eltorito.img" -p /boot/grub \
    "${image_mods[@]}"

# El Torito can only describe a boot image under 32 MiB. The kernel and
# initramfs stay on the ISO; this small image is the signed bootloader.
truncate -s 16M "$stage/efi.img"
mkfs.vfat -n ESPLIVE "$stage/efi.img" >/dev/null
export MTOOLS_SKIP_CHECK=1
mmd -i "$stage/efi.img" ::/EFI
mmd -i "$stage/efi.img" ::/EFI/BOOT
mmd -i "$stage/efi.img" ::/EFI/fedora
mcopy -i "$stage/efi.img" "$stage/shimx64.efi" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$stage/efi.img" "$stage/grubx64.efi" ::/EFI/BOOT/grubx64.efi
mcopy -i "$stage/efi.img" "$stage/grubx64.efi" ::/EFI/fedora/grubx64.efi
if [[ -f "$stage/mmx64.efi" ]]; then
    mcopy -i "$stage/efi.img" "$stage/mmx64.efi" ::/EFI/BOOT/mmx64.efi
fi
mcopy -i "$stage/efi.img" "$stage/grub.cfg" ::/EFI/BOOT/grub.cfg
mcopy -i "$stage/efi.img" "$stage/grub.cfg" ::/EFI/fedora/grub.cfg
esp_bytes="$(stat -c %s "$stage/efi.img")"
if (( esp_bytes >= 32 * 1024 * 1024 )); then
    echo "EFI boot image is too large for El Torito." >&2
    exit 1
fi
cp -a "$stage/efi.img" "$stage/iso/EFI/BOOT/efiboot.img"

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
    -eltorito-alt-boot \
    -e EFI/BOOT/efiboot.img \
    -no-emul-boot \
    -isohybrid-gpt-basdat \
    -o "$iso" \
    "$stage/iso"

python3 - "$stage/shimx64.efi" "$stage/grubx64.efi" <<'PY'
import sys
from pathlib import Path

def authenticode(path: Path) -> bool:
    data = path.read_bytes()
    if data[:2] != b"MZ" or len(data) < 0x40:
        return False
    pe = int.from_bytes(data[0x3C:0x40], "little")
    if data[pe:pe + 4] != b"PE\0\0":
        return False
    magic = int.from_bytes(data[pe + 24:pe + 26], "little")
    if magic == 0x20B:
        directory = pe + 24 + 112
    elif magic == 0x10B:
        directory = pe + 24 + 96
    else:
        return False
    security = directory + 4 * 8
    size = int.from_bytes(data[security + 4:security + 8], "little")
    return size > 0

for name in sys.argv[1:]:
    blob = Path(name)
    if not authenticode(blob):
        raise SystemExit(f"{blob.name} has no Authenticode signature")
    print(f"signed: {blob.name}")
PY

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
