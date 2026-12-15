#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a SurfOS disk image. The disk passphrase is read from the environment
# and written only to a temporary config that is deleted on exit. It is not
# printed.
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

if [[ "$(id -u)" -eq 0 ]]; then
    podman=(podman)
else
    podman=(sudo podman)
fi

tmp="$(mktemp)"
passfile="$(mktemp)"
trap 'rm -f "$tmp" "$passfile"' EXIT
printf '%s' "$SURFOS_INSTALL_PASSPHRASE" >"$passfile"
chmod 600 "$passfile"
python3 - "$tmp" <<'PY'
import os
import pathlib
import sys

passphrase = os.environ["SURFOS_INSTALL_PASSPHRASE"]
if not passphrase or any(char in passphrase for char in "\n\"\\"):
    raise SystemExit("passphrase must be one line and must not contain quotes")
pathlib.Path(sys.argv[1]).write_text(
    "[[customizations.user]]\n"
    'name = "surfer"\n'
    f'password = "{passphrase}"\n'
    'groups = ["surfos"]\n',
    encoding="utf-8",
)
os.chmod(sys.argv[1], 0o600)
PY

screens="${SURFOS_CI_SCREENS:-0}"
build_args=(--build-arg "SURFOS_DEVELOPER=${SURFOS_DEVELOPER:-0}")
if [[ "$screens" == "1" ]]; then
    build_args+=(--build-arg SURFOS_CI_SCREENS=1)
fi

"${podman[@]}" build \
    --file os/Containerfile \
    "${build_args[@]}" \
    --secret "id=surfos-pass,src=${passfile}" \
    --tag surfos:latest \
    --tag docker.io/library/surfos:latest \
    "$root"

mkdir -p "$root/out/qcow2"
raw="$root/out/disk.raw"
truncate -s 20G "$raw"
loop="$(sudo losetup --find --show "$raw")"
trap 'rm -f "$tmp" "$passfile"; sudo losetup -d "$loop" >/dev/null 2>&1 || true' EXIT
# Install the bootc image onto a disk. The image builder's storage mount is
# denied on this runner, and bootc writes the disk from the image itself.
"${podman[@]}" run --rm --privileged --pid=host \
    --security-opt apparmor=unconfined \
    --security-opt seccomp=unconfined \
    -v /var/lib/containers:/var/lib/containers \
    -v /dev:/dev \
    docker.io/library/surfos:latest \
    bootc install to-disk --wipe --filesystem ext4 --block-setup direct --skip-fetch-check "$loop"
sudo losetup -d "$loop"
qemu-img convert -f raw -O qcow2 "$raw" "$root/out/qcow2/disk.qcow2"
rm -f "$raw"

echo "image: $root/out"
