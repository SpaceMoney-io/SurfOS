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
# The builder bind-mounts container storage. An overlay store cannot be
# remounted on this runner, so hand it a vfs copy of the finished image.
archive="$(mktemp /tmp/surfos-oci.XXXXXX)"
vfs=/var/lib/containers/vfs
storage_conf="$(mktemp)"
trap 'rm -f "$tmp" "$archive" "$storage_conf"' EXIT
"${podman[@]}" save --format oci-archive -o "$archive" docker.io/library/surfos:latest
sudo rm -rf /var/lib/containers/storage
sudo mkdir -p "$vfs"
sudo podman --root "$vfs" --storage-driver vfs load -i "$archive"
rm -f "$archive"
cat >"$storage_conf" <<'EOF'
[storage]
driver = "vfs"
graphroot = "/var/lib/containers/storage"
runroot = "/run/containers/storage"
EOF
while read -r target; do
    sudo mount --make-rshared "$target" || true
done < <(findmnt -rn -o TARGET)
"${podman[@]}" run --rm --privileged \
    -v "$root/out:/output" \
    -v "$tmp:/config.toml:ro" \
    -v "$vfs:/var/lib/containers/storage" \
    -v "$storage_conf:/etc/containers/storage.conf:ro" \
    quay.io/centos-bootc/bootc-image-builder:latest \
    --type qcow2 \
    --rootfs ext4 \
    --chown "$(id -u):$(id -g)" \
    --config /config.toml \
    docker.io/library/surfos:latest

echo "image: $root/out"
