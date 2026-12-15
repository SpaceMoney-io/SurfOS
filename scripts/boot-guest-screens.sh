#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Boot the built qcow2 and collect QMP screendumps. The disk passphrase, when
# set, is read from the environment and is not printed.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ ! -e /dev/kvm ]]; then
    echo "KERNEL==\"kvm\", GROUP=\"kvm\", MODE=\"0666\", OPTIONS+=\"static_node=kvm\"" |
        sudo tee /etc/udev/rules.d/99-kvm4all.rules >/dev/null
    sudo udevadm control --reload-rules || true
    sudo udevadm trigger --name-match=kvm || true
    sleep 1
fi

export SURFOS_ROOT="$root"
export SURFOS_SCREEN_DIR="${SURFOS_SCREEN_DIR:-$root/screens}"
if [[ -e /dev/kvm ]]; then
    export SURFOS_ACCEL=kvm
else
    echo "KVM is not available; booting with TCG" >&2
    export SURFOS_ACCEL=tcg
fi

python3 scripts/qmp_boot_screens.py
find "$SURFOS_SCREEN_DIR/png" -type f -name '*.png' -print
