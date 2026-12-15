#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Documented production seal. The signing key must already exist outside git.
set -euo pipefail

key="${SURFOS_SECUREBOOT_KEY:-}"
cert="${SURFOS_SECUREBOOT_CERT:-}"
if [[ -z "$key" || -z "$cert" ]]; then
    echo "Set SURFOS_SECUREBOOT_KEY and SURFOS_SECUREBOOT_CERT to files outside the repository." >&2
    exit 2
fi
case "$key" in
    "$(pwd)"/*) echo "Refusing a key path inside the repository." >&2; exit 2 ;;
esac

echo "A sealed UKI is produced in the image build with:"
echo "  bootc container ukify --rootfs <root> --kernel-dir <kver> -- \\"
echo "    --output <kver>.efi --signtool sbsign \\"
echo "    --secureboot-private-key <key> --secureboot-certificate <cert>"
echo "The kernel command line from /usr/lib/bootc/kargs.d is baked into that UKI."
echo "This helper does not run the seal unless SURFOS_RUN_SEAL=1 and a rootfs is mounted at SURFOS_ROOTFS."

if [[ "${SURFOS_RUN_SEAL:-0}" != "1" ]]; then
    exit 0
fi
test -d "${SURFOS_ROOTFS:-}"
kver="$(ls "${SURFOS_ROOTFS}/lib/modules" | head -n 1)"
bootc container ukify \
    --rootfs "$SURFOS_ROOTFS" \
    --kernel-dir "${SURFOS_ROOTFS}/lib/modules/${kver}" \
    -- \
    --output "${SURFOS_UKI_OUT:-uki.efi}" \
    --signtool sbsign \
    --secureboot-private-key "$key" \
    --secureboot-certificate "$cert"
