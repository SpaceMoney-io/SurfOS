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

# Overlay storage cannot be remounted by the image builder on this runner,
# and a second copy of the image does not fit. Build in a vfs store and reuse it.
sudo rm -rf /var/lib/containers/storage /var/lib/containers/cache
sudo mkdir -p /etc/containers /var/lib/containers/storage /run/containers/storage
sudo tee /etc/containers/storage.conf >/dev/null <<'EOF'
[storage]
driver = "vfs"
graphroot = "/var/lib/containers/storage"
runroot = "/run/containers/storage"
EOF

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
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
    --tag surfos:latest \
    --tag docker.io/library/surfos:latest \
    "$root"

mkdir -p out
while read -r target; do
    sudo mount --make-rshared "$target" || true
done < <(findmnt -rn -o TARGET)
"${podman[@]}" run --rm --privileged \
    -v "$root/out:/output" \
    -v "$tmp:/config.toml:ro" \
    -v /var/lib/containers/storage:/var/lib/containers/storage \
    -v /etc/containers/storage.conf:/etc/containers/storage.conf:ro \
    quay.io/centos-bootc/bootc-image-builder:latest \
    --type qcow2 \
    --rootfs ext4 \
    --chown "$(id -u):$(id -g)" \
    --config /config.toml \
    docker.io/library/surfos:latest

echo "image: $root/out"
