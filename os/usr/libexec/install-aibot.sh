#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install the pinned AI-Bot archive into the image. Runtime never fetches it.
set -euo pipefail

lock=/usr/share/surfos/aibot.lock
commit="$(awk -F= '/^commit /{gsub(/[" ]/,"",$2); print $2}' "$lock")"
want="$(awk -F= '/^sha256 /{gsub(/[" ]/,"",$2); print $2}' "$lock")"
test "${#commit}" -eq 40
test "${#want}" -eq 64

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 120 \
    -o "$tmp" \
    "https://github.com/SpaceMoney-io/AI-Bot-workup/archive/${commit}.tar.gz"
got="$(sha256sum "$tmp" | awk '{print $1}')"
if [[ "$got" != "$want" ]]; then
    echo "AI-Bot archive checksum mismatch" >&2
    exit 1
fi

workdir="$(mktemp -d)"
tar -xzf "$tmp" -C "$workdir"
src="$(echo "$workdir"/AI-Bot-workup-"$commit")"
python3 -m venv /usr/lib/surfos/aibot-venv
/usr/lib/surfos/aibot-venv/bin/pip install --no-cache-dir "$src"
ln -sfn /usr/lib/surfos/aibot-venv/bin/aibot /usr/bin/aibot
rm -rf "$workdir"
echo "AI-Bot ${commit} installed"
