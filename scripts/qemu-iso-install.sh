#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Boot the installer ISO on a blank disk and save QMP screenshots.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
iso="${1:-}"
if [[ -z "$iso" ]]; then
    iso="$(find "$root/out" -name '*.iso' -print -quit || true)"
fi
if [[ -z "$iso" || ! -f "$iso" ]]; then
    echo "No installer ISO. Run scripts/build-iso.sh first." >&2
    exit 1
fi

mode="${SURFOS_ISO_FIRMWARE:-uefi}"
name="${SURFOS_ISO_SHOT:-installer-${mode}}"
work="$root/out/usb-work"
shots="$root/screens/usb"
mkdir -p "$work" "$shots"
disk="$work/${name}.qcow2"
rm -f "$disk"

args=(
    --iso "$iso"
    --disk "$disk"
    --work "$work"
    --shots "$shots"
    --firmware "$mode"
    --name "$name"
)
if [[ "${SURFOS_CI_INSTALL:-0}" == "1" ]]; then
    if [[ -z "${SURFOS_INSTALL_PASSPHRASE:-}" ]]; then
        echo "Set SURFOS_INSTALL_PASSPHRASE for the CI install." >&2
        exit 2
    fi
    args+=(--ci-install --passphrase "$SURFOS_INSTALL_PASSPHRASE" --account "${SURFOS_CI_ACCOUNT:-surfer}")
fi

python3 "$root/scripts/qmp_usb_install.py" "${args[@]}"
echo "screenshots: $shots"
