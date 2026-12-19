#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Download the pinned content-blocker package and check its SHA-256.
set -euo pipefail

lock="${1:?lock file}"
dest="${2:?destination directory}"

eval "$(
python3 - "$lock" <<'PY'
import shlex
import sys
from pathlib import Path

vals = {}
for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    line = line.split("#", 1)[0].strip()
    if not line or "=" not in line:
        continue
    key, value = line.split("=", 1)
    vals[key.strip()] = value.strip().strip('"')
for key in ("ublock_url", "ublock_sha256"):
    if key not in vals:
        raise SystemExit(f"missing {key}")
print(f"ublock_url={shlex.quote(vals['ublock_url'])}")
print(f"ublock_sha256={shlex.quote(vals['ublock_sha256'])}")
PY
)"

case "$ublock_url" in
    https://*) ;;
    *) echo "content blocker URL is not https" >&2; exit 1 ;;
esac
test "${#ublock_sha256}" -eq 64

mkdir -p "$dest"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 120 \
    -o "$tmp" "$ublock_url"
got="$(sha256sum "$tmp" | awk '{print $1}')"
if [[ "$got" != "$ublock_sha256" ]]; then
    echo "content blocker checksum mismatch" >&2
    exit 1
fi
install -m 0644 "$tmp" "$dest/uBlock0@raymondhill.net.xpi"
echo "content blocker pin matches"
