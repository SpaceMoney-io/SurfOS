#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Boot a built SurfOS qcow2. Firmware and a TPM are used when the tools exist.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
image="${1:-$root/out/surfos.qcow2}"
if [[ ! -f "$image" ]]; then
    # bootc-image-builder names the file from the image type.
    image="$(find "$root/out" -name '*.qcow2' -print -quit || true)"
fi
if [[ -z "${image}" || ! -f "$image" ]]; then
    echo "No qcow2 found. Run scripts/build-image.sh first." >&2
    exit 1
fi

args=(
    -m 4096
    -smp 2
    -enable-kvm
    -cpu host
    -drive "file=${image},if=virtio,format=qcow2"
    -device virtio-net-pci,netdev=n0
    -netdev user,id=n0
    -vga virtio
    -display gtk
)

if [[ -f /usr/share/OVMF/OVMF_CODE.fd ]]; then
    args+=(-drive "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE.fd")
fi

if command -v swtpm >/dev/null 2>&1; then
    tpm="$(mktemp -d)"
    swtpm socket --tpm2 --ctrl "type=unixio,path=${tpm}/swtpm.sock" --flags not-need-init --tpmstate "dir=${tpm}" &
    args+=(-chardev "socket,id=chrtpm,path=${tpm}/swtpm.sock" -tpmdev emulator,id=tpm0,chardev=chrtpm -device tpm-tis,tpmdev=tpm0)
fi

exec qemu-system-x86_64 "${args[@]}"
