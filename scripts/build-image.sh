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
reg_conf="$(mktemp)"
trap 'rm -f "$tmp" "$reg_conf"; "${podman[@]}" rm -f surfos-registry >/dev/null 2>&1 || true' EXIT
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
# The image builder cannot remount the host's overlay storage on this runner.
# Hand it the image through a local registry instead.
cat >"$reg_conf" <<'EOF'
[[registry]]
location = "localhost:5000"
insecure = true
EOF
"${podman[@]}" rm -f surfos-registry >/dev/null 2>&1 || true
"${podman[@]}" run --rm -d --name surfos-registry -p 127.0.0.1:5000:5000 docker.io/library/registry:2
ready=0
for _ in $(seq 1 40); do
    if curl --silent --fail --max-time 2 http://127.0.0.1:5000/v2/ >/dev/null; then
        ready=1
        break
    fi
    sleep 1
done
if [[ "$ready" != 1 ]]; then
    echo "local image registry did not start" >&2
    exit 1
fi
"${podman[@]}" tag docker.io/library/surfos:latest localhost:5000/surfos:latest
"${podman[@]}" push --tls-verify=false localhost:5000/surfos:latest
"${podman[@]}" run --rm --privileged --network host \
    -v "$root/out:/output" \
    -v "$tmp:/config.toml:ro" \
    -v "$reg_conf:/etc/containers/registries.conf.d/050-localhost.conf:ro" \
    quay.io/centos-bootc/bootc-image-builder:latest \
    --type qcow2 \
    --rootfs ext4 \
    --chown "$(id -u):$(id -g)" \
    --config /config.toml \
    localhost:5000/surfos:latest

echo "image: $root/out"
