#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a SurfOS disk image. The disk passphrase is read from the environment
# and written only to a temporary kickstart that is deleted on exit.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ -z "${SURFOS_INSTALL_PASSPHRASE:-}" ]]; then
    echo "Set SURFOS_INSTALL_PASSPHRASE in the environment. It is not stored in git." >&2
    exit 2
fi

if ! command -v podman >/dev/null 2>&1; then
    echo "podman is required to build the image." >&2
    exit 1
fi

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
python3 - "$tmp" <<'PY'
import os
import pathlib
import sys
template = pathlib.Path("os/installer/lab.ks.in").read_text(encoding="utf-8")
passphrase = os.environ["SURFOS_INSTALL_PASSPHRASE"]
if "@" in passphrase or "\n" in passphrase:
    raise SystemExit("passphrase must not contain @ or a newline")
pathlib.Path(sys.argv[1]).write_text(template.replace("@DISK_PASSPHRASE@", passphrase), encoding="utf-8")
PY

developer="${SURFOS_DEVELOPER:-0}"
podman build \
    --file os/Containerfile \
    --build-arg "SURFOS_DEVELOPER=${developer}" \
    --tag surfos:latest \
    "$root"

mkdir -p out
podman run --rm --privileged \
    -v "$root/out:/output" \
    -v "$tmp:/config.ks:ro" \
    quay.io/centos-bootc/bootc-image-builder:latest \
    --type qcow2 \
    --local \
    surfos:latest

echo "image: $root/out"
