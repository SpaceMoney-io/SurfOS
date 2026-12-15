#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Fail when Mozilla's current ESR is newer than browser/ESR.lock.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
lock="$root/browser/ESR.lock"
pin="$(
python3 - "$lock" <<'PY'
import sys
from pathlib import Path
for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    line = line.split("#", 1)[0].strip()
    if line.startswith("version"):
        print(line.split("=", 1)[1].strip().strip('"'))
        break
PY
)"
live="$(
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 30 \
    https://product-details.mozilla.org/1.0/firefox_versions.json \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["FIREFOX_ESR"])'
)"
if [[ "$pin" != "$live" ]]; then
    echo "SurfOS Browser pin ${pin} is behind the current ESR ${live}." >&2
    echo "Rebase browser/patches, update browser/ESR.lock, and ship the result through Tide." >&2
    exit 1
fi
echo "ESR pin ${pin} matches upstream"
