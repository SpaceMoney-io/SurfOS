#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a hybrid SurfOS installer ISO from the bootc image.
# SURFOS_CI_INSTALL=1 embeds the CI-only unattended marker. Release builds
# leave that variable unset.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if ! command -v podman >/dev/null 2>&1; then
    echo "podman is required to build the installer ISO." >&2
    exit 1
fi

if [[ "$(id -u)" -eq 0 ]]; then
    podman=(podman)
else
    podman=(sudo podman)
fi

ci="${SURFOS_CI_INSTALL:-0}"
if [[ "$ci" != "0" && "$ci" != "1" ]]; then
    echo "SURFOS_CI_INSTALL must be 0 or 1." >&2
    exit 2
fi

mkdir -p out
screens="${SURFOS_CI_SCREENS:-0}"
build_args=(--build-arg "SURFOS_DEVELOPER=${SURFOS_DEVELOPER:-0}" --build-arg "SURFOS_CI_INSTALL=${ci}")
if [[ "$screens" == "1" ]]; then
    build_args+=(--build-arg SURFOS_CI_SCREENS=1)
fi

"${podman[@]}" build \
    --file os/Containerfile \
    "${build_args[@]}" \
    --tag localhost/surfos:latest \
    "$root"

if [[ "$(id -u)" -eq 0 ]]; then
    "$root/scripts/pack-hybrid-iso.sh"
else
    sudo -E "$root/scripts/pack-hybrid-iso.sh"
fi
