#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Sign an image manifest. The secret stays in the environment.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "usage: scripts/sign-release.sh MANIFEST [OUTPUT]" >&2
    exit 2
fi
if [[ -z "${SURFOS_SIGNING_KEY:-}" ]]; then
    echo "Set SURFOS_SIGNING_KEY to 64 hex characters. Do not pass it as an argument." >&2
    exit 2
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
output="${2:-$root/out/image.sig}"
mkdir -p "$(dirname "$output")"
cargo run --quiet --manifest-path "$root/components/Cargo.toml" -p surfos-installer -- \
    sign "$1" --output "$output"
echo "Signature written. Do not commit the signing key."
