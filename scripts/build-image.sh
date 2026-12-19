#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a SurfOS disk image. The disk passphrase is read from the environment
# and written only to a temporary config that is deleted on exit. It is not
# printed.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ -z "${SURFOS_INSTALL_PASSPHRASE:-}" ]]; then
    echo "Set SURFOS_INSTALL_PASSPHRASE in the environment. It is not stored in git." >&2
    exit 2
fi

if ! command -v podman >/dev/null 2>&1; then
    echo "podman is required to build the image." >&2
    exit 1
fi

if [[ "$(id -u)" -eq 0 ]]; then
    podman=(podman)
else
    podman=(sudo podman)
fi

tmp="$(mktemp)"
passfile="$(mktemp)"
engine_copied=0
cleanup() {
    rm -f "$tmp" "$passfile"
    if [[ "$engine_copied" == 1 ]]; then
        rm -f "$root/browser/engine/surfos-browser.tar.xz" \
            "$root/browser/engine/SHA256SUMS" \
            "$root/browser/engine/engine.sig" \
            "$root/browser/engine/engine.pub"
    fi
    if [[ -n "${mnt:-}" ]]; then
        sudo umount "$mnt/boot/efi" >/dev/null 2>&1 || true
        sudo umount "$mnt" >/dev/null 2>&1 || true
    fi
    if [[ -n "${loop:-}" ]]; then
        sudo losetup -d "$loop" >/dev/null 2>&1 || true
    fi
}
trap cleanup EXIT
printf '%s' "$SURFOS_INSTALL_PASSPHRASE" >"$passfile"
chmod 600 "$passfile"
if [[ -n "${SURFOS_BROWSER_ENGINE:-}" && -f "${SURFOS_BROWSER_ENGINE}" ]]; then
    mkdir -p "$root/browser/engine"
    cp "${SURFOS_BROWSER_ENGINE}" "$root/browser/engine/surfos-browser.tar.xz"
    engine_dir="$(dirname "${SURFOS_BROWSER_ENGINE}")"
    for extra in SHA256SUMS engine.sig engine.pub; do
        if [[ -f "$engine_dir/$extra" ]]; then
            cp "$engine_dir/$extra" "$root/browser/engine/$extra"
        fi
    done
    engine_copied=1
fi
python3 - "$tmp" <<'PY'
import os
import pathlib
import sys

passphrase = os.environ["SURFOS_INSTALL_PASSPHRASE"]
if not passphrase or any(char in passphrase for char in "\n\"\\"):
    raise SystemExit("passphrase must be one line and must not contain quotes")
pathlib.Path(sys.argv[1]).write_text(
    "[[customizations.user]]\n"
    'name = "surfer"\n'
    f'password = "{passphrase}"\n'
    'groups = ["surfos"]\n',
    encoding="utf-8",
)
os.chmod(sys.argv[1], 0o600)
PY

screens="${SURFOS_CI_SCREENS:-0}"
build_args=(--build-arg "SURFOS_DEVELOPER=${SURFOS_DEVELOPER:-0}")
if [[ "$screens" == "1" ]]; then
    build_args+=(--build-arg SURFOS_CI_SCREENS=1)
fi

"${podman[@]}" build \
    --file os/Containerfile \
    "${build_args[@]}" \
    --secret "id=surfos-pass,src=${passfile}" \
    --tag surfos:latest \
    --tag docker.io/library/surfos:latest \
    "$root"

mkdir -p "$root/out/qcow2"
sudo apt-get install -y -qq parted dosfstools e2fsprogs >/dev/null
raw="$root/out/disk.raw"
truncate -s 20G "$raw"
loop="$(sudo losetup --find --show "$raw")"
mnt=/mnt/surfos
# A blank loop device has no partitions, and bootc refuses that. Build the
# disk layout here and install the image onto the mounted root.
sudo parted -s "$loop" mklabel gpt \
    mkpart ESP fat32 1MiB 513MiB \
    set 1 esp on \
    mkpart root ext4 513MiB 100%
sudo partx -u "$loop"
sudo mkfs.vfat -F 32 "${loop}p1"
sudo mkfs.ext4 -F "${loop}p2"
sudo mkdir -p "$mnt"
sudo mount "${loop}p2" "$mnt"
sudo mkdir -p "$mnt/boot/efi"
sudo mount "${loop}p1" "$mnt/boot/efi"
"${podman[@]}" run --rm --privileged --pid=host \
    --security-opt apparmor=unconfined \
    --security-opt seccomp=unconfined \
    -v /var/lib/containers:/var/lib/containers \
    -v /dev:/dev \
    -v "$mnt:/target" \
    docker.io/library/surfos:latest \
    bootc install to-filesystem /target
sudo umount "$mnt/boot/efi"
sudo umount "$mnt"
sudo losetup -d "$loop"
qemu-img convert -f raw -O qcow2 "$raw" "$root/out/qcow2/disk.qcow2"
rm -f "$raw"

echo "image: $root/out"
