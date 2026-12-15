#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Compile SurfOS Browser in time slices so a runner limit can resume via sccache.
# Packages a tarball, SHA-256, and an ed25519 signature when the binary exists.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="${SURFOS_BROWSER_WORK:-${RUNNER_TEMP:-/tmp}/surfos-browser-build}"
export SURFOS_BROWSER_WORK="$work"
export SURFOS_BROWSER_KEEP=1
export PATH="${HOME}/.cargo/bin:${PATH}"
export SCCACHE_DIR="${SCCACHE_DIR:-${HOME}/.cache/sccache}"
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-sccache}"
export CC="${CC:-sccache clang}"
export CXX="${CXX:-sccache clang++}"
mkdir -p "$SCCACHE_DIR"

"$root/scripts/build-browser.sh"
src="$(find "$work" -mindepth 1 -maxdepth 1 -type d -name 'firefox-*' | head -n 1)"
test -n "$src"
if ! command -v cbindgen >/dev/null 2>&1; then
    cargo install cbindgen
fi
if [[ -z "${LIBCLANG_PATH:-}" ]]; then
    libclang="$(find /usr/lib /usr/lib64 -name 'libclang.so*' -print -quit 2>/dev/null || true)"
    if [[ -n "$libclang" ]]; then
        export LIBCLANG_PATH="$(dirname "$libclang")"
    fi
fi
export MOZCONFIG="$src/surfos.mozconfig"
cd "$src"
if [[ ! -x ./mach ]]; then
    echo "mach is missing from the ESR tree" >&2
    exit 1
fi
obj="$src/obj-surfos/dist/bin"
produced=0
for stage in 1 2 3 4 5 6; do
    echo "compile stage ${stage}"
    set +e
    timeout --signal=TERM 45m ./mach build
    code=$?
    set -e
    if [[ -x "$obj/surfos-browser" ]]; then
        produced=1
        break
    fi
    if [[ "$code" -ne 0 && "$code" -ne 124 ]]; then
        echo "mach build failed with ${code}" >&2
        exit "$code"
    fi
    echo "stage ${stage} paused; sccache keeps objects for the next slice"
done

if command -v sccache >/dev/null 2>&1; then
    sccache --show-stats || true
fi

if [[ "$produced" != 1 ]]; then
    echo "compiled binary is not ready; rerun this workflow to resume from sccache" >&2
    exit 2
fi

mkdir -p "$obj/distribution"
cp "$root/browser/policies/policies.json" "$obj/distribution/policies.json"
out="${SURFOS_ENGINE_OUT:-$root/browser/engine}"
mkdir -p "$out"
pack="$(mktemp -d)"
mkdir -p "$pack/lib"
cp -a "$obj/." "$pack/lib/"
tar -C "$pack" -cJf "$out/surfos-browser.tar.xz" lib
rm -rf "$pack"
sha="$(sha256sum "$out/surfos-browser.tar.xz" | awk '{print $1}')"
printf '%s  surfos-browser.tar.xz\n' "$sha" > "$out/SHA256SUMS"

if [[ -z "${SURFOS_SIGNING_KEY:-}" ]]; then
    SURFOS_SIGNING_KEY="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
    export SURFOS_SIGNING_KEY
    echo "generated a build signing key; it is published with the artifact and is not a Tide key"
fi
cargo run --quiet --locked --manifest-path "$root/components/Cargo.toml" --bin surfos-browser -- \
    --sign "$out/surfos-browser.tar.xz" > "$out/engine.sig"
cargo run --quiet --locked --manifest-path "$root/components/Cargo.toml" --bin surfos-browser -- \
    --public-key > "$out/engine.pub"
echo "engine sha256 ${sha}"
