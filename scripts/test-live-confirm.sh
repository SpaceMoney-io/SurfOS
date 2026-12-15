#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# The live installer must not write a disk snippet unless the phrase is ERASE.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
script="$root/os/usr/libexec/surfos-live-confirm"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

block="$tmp/sys/block"
mkdir -p "$block/nvme0n1/device" "$block/sda/device" "$block/sr0"
printf '209715200\n' >"$block/nvme0n1/size"
printf '0\n' >"$block/nvme0n1/removable"
printf 'Samsung SSD 990\n' >"$block/nvme0n1/device/model"
printf '78125000\n' >"$block/sda/size"
printf '1\n' >"$block/sda/removable"
printf 'Flash Drive\n' >"$block/sda/device/model"
printf '8388608\n' >"$block/sr0/size"
printf '1\n' >"$block/sr0/removable"

stamp="$tmp/confirmed.ks"
set +e
output="$(SURFOS_SYS_BLOCK="$block" SURFOS_STAMP="$stamp" "$script" --apply <<'EOF'
nope
EOF
)"
status=$?
set -e
test "$status" -ne 0
test ! -f "$stamp"
printf '%s\n' "$output" | grep -q 'Samsung SSD 990'
printf '%s\n' "$output" | grep -q 'nvme0n1'
if printf '%s\n' "$output" | grep -q 'Flash Drive'; then
    echo "removable disk was offered" >&2
    exit 1
fi

SURFOS_SYS_BLOCK="$block" SURFOS_STAMP="$stamp" "$script" <<'EOF'
ERASE
surfer
correct-horse
EOF
grep -q 'clearpart --all --initlabel --drives=nvme0n1' "$stamp"
grep -q -- '--luks-version=luks2' "$stamp"
grep -q 'user --name=surfer' "$stamp"
rm -f "$stamp"

set +e
SURFOS_SYS_BLOCK="$block" SURFOS_STAMP="$stamp" "$script" --unattended
status=$?
set -e
test "$status" -ne 0
test ! -f "$stamp"

fw="$tmp/fw/opt/surfos"
mkdir -p "$fw/go" "$fw/user" "$fw/pass" "$fw/disk"
printf '1' >"$fw/go/raw"
printf 'surfer' >"$fw/user/raw"
printf 'correct-horse' >"$fw/pass/raw"
printf 'nvme0n1' >"$fw/disk/raw"
SURFOS_SYS_BLOCK="$block" SURFOS_STAMP="$stamp" SURFOS_FW_CFG="$tmp/fw" "$script" --unattended --fw-cfg "$tmp/fw"
grep -q 'drives=nvme0n1' "$stamp"
grep -q 'bootc install to-filesystem' "$script"
if grep -q 'tar --one-file-system' "$script"; then
    echo "the installer must not copy the live root" >&2
    exit 1
fi
echo "live installer confirmation checks passed"
