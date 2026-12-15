#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Install the pinned WASI sysroot and print its absolute path.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
lock="$root/browser/wasi-sysroot.lock"
dest="${SURFOS_WASI_SYSROOT:-${HOME:-/tmp}/.cache/surfos-wasi/sysroot}"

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
for key in ("archive", "sha256"):
    if key not in vals or not vals[key]:
        raise SystemExit(f"missing {key}")
print(f"archive={shlex.quote(vals['archive'])}")
print(f"sha256={shlex.quote(vals['sha256'])}")
PY
)"

case "$archive" in
    https://*) ;;
    *) echo "WASI sysroot URL is not https" >&2; exit 1 ;;
esac
test "${#sha256}" -eq 64

marker="$dest/.sha256"
if [[ -f "$marker" && "$(cat "$marker")" == "$sha256" && -f "$dest/include/string.h" ]]; then
    printf '%s\n' "$dest"
    exit 0
fi

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 180 \
    -o "$tmp" "$archive"
got="$(sha256sum "$tmp" | awk '{print $1}')"
if [[ "$got" != "$sha256" ]]; then
    echo "WASI sysroot checksum mismatch" >&2
    exit 1
fi
rm -rf "$dest"
mkdir -p "$(dirname "$dest")"
extract="$(mktemp -d)"
tar -xzf "$tmp" -C "$extract"
inner="$(find "$extract" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
test -n "$inner"
mv "$inner" "$dest"
rmdir "$extract"
printf '%s\n' "$sha256" > "$marker"
printf '%s\n' "$dest"
