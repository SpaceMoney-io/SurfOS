#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Required boot health. A failure asks the image runtime to roll back.
set -euo pipefail

enforce="$(cat /sys/fs/selinux/enforce)"
test "$enforce" = "1"

if ! nft list ruleset | grep -q "policy drop"; then
    echo "inbound policy is not default-deny" >&2
    exit 1
fi

if [[ ! -f /run/ostree-booted ]] && ! findmnt -n -o FSTYPE / | grep -Eq 'composefs|overlay'; then
    echo "immutable image root is not booted" >&2
    exit 1
fi

if [[ -f /usr/share/surfos/require-secure-boot ]]; then
    sb="$(od -An -t u1 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c 2>/dev/null | awk '{print $5}')"
    test "$sb" = "1"
fi
