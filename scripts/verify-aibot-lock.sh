#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Re-download the pinned archive and compare it to the recorded checksum.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
lock="$root/os/usr/share/surfos/aibot.lock"
commit="$(awk -F= '/^commit /{gsub(/[" ]/,"",$2); print $2}' "$lock")"
want="$(awk -F= '/^sha256 /{gsub(/[" ]/,"",$2); print $2}' "$lock")"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 120 \
    -o "$tmp" \
    "https://github.com/SpaceMoney-io/AI-Bot-workup/archive/${commit}.tar.gz"
got="$(sha256sum "$tmp" | awk '{print $1}')"
test "$got" = "$want"
echo "AI-Bot ${commit} checksum matches"
