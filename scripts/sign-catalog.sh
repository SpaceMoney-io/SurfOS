#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -z "${SURFOS_SIGNING_KEY:-}" ]]; then
    echo "Set SURFOS_SIGNING_KEY to 64 hex characters. Do not pass it as an argument." >&2
    exit 2
fi
cargo run --quiet --manifest-path "$root/components/Cargo.toml" -p surfos-harbor -- \
    --catalog "$root/apps/catalog.json" \
    sign --output "$root/out/catalog.json.sig"
echo "Signature is in out/catalog.json.sig. Do not commit a production signature key."
