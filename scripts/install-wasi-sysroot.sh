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
for key in ("archive", "sha256", "compiler_rt_archive", "compiler_rt_sha256"):
    if key not in vals or not vals[key]:
        raise SystemExit(f"missing {key}")
print(f"archive={shlex.quote(vals['archive'])}")
print(f"sha256={shlex.quote(vals['sha256'])}")
print(f"compiler_rt_archive={shlex.quote(vals['compiler_rt_archive'])}")
print(f"compiler_rt_sha256={shlex.quote(vals['compiler_rt_sha256'])}")
PY
)"

case "$archive" in
    https://*) ;;
    *) echo "WASI sysroot URL is not https" >&2; exit 1 ;;
esac
case "$compiler_rt_archive" in
    https://*) ;;
    *) echo "WASI compiler-rt URL is not https" >&2; exit 1 ;;
esac
test "${#sha256}" -eq 64
test "${#compiler_rt_sha256}" -eq 64

marker="$dest/.sha256"
if [[ ! -f "$marker" || "$(cat "$marker")" != "$sha256" || ! -f "$dest/include/string.h" ]]; then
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
    rm -rf "$extract"
    printf '%s\n' "$sha256" > "$marker"
    rm -f "$tmp"
    trap - EXIT
fi

rt_dest="$(dirname "$dest")/compiler-rt"
rt_marker="$rt_dest/.sha256"
if [[ ! -f "$rt_marker" || "$(cat "$rt_marker")" != "$compiler_rt_sha256" || ! -f "$rt_dest/wasm32-unknown-wasip1/libclang_rt.builtins.a" ]]; then
    rt_tmp="$(mktemp)"
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 180 \
        -o "$rt_tmp" "$compiler_rt_archive"
    rt_got="$(sha256sum "$rt_tmp" | awk '{print $1}')"
    if [[ "$rt_got" != "$compiler_rt_sha256" ]]; then
        echo "WASI compiler-rt checksum mismatch" >&2
        rm -f "$rt_tmp"
        exit 1
    fi
    rt_extract="$(mktemp -d)"
    tar -xzf "$rt_tmp" -C "$rt_extract"
    rm -f "$rt_tmp"
    rt_inner="$(find "$rt_extract" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
    test -n "$rt_inner"
    test -f "$rt_inner/wasm32-unknown-wasip1/libclang_rt.builtins.a"
    rm -rf "$rt_dest"
    mv "$rt_inner" "$rt_dest"
    rm -rf "$rt_extract"
    printf '%s\n' "$compiler_rt_sha256" > "$rt_marker"
fi
printf '%s\n' "$dest"
