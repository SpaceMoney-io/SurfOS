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
export NEEDRESTART_SUSPEND=1
export SCCACHE_DIR="${SCCACHE_DIR:-${HOME}/.cache/sccache}"
# sccache cannot resume a Rust crate that the slice timeout kills. Leave rustc
# unwrapped so Cargo incremental state in the object directory survives.
unset RUSTC_WRAPPER
mkdir -p "$SCCACHE_DIR" "$HOME/.cargo"
# Do not set CARGO_INCREMENTAL. sccache rejects that variable during the C
# compiler checks. Cargo still reads incremental from this config.
printf '%s\n' '[build]' 'incremental = true' > "$HOME/.cargo/config.toml"

clang_mm() {
    "$1" --version | sed -n 's/.*clang version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n 1
}
clang_new_enough() {
    local ver="$1"
    [[ -n "$ver" ]] || return 1
    [[ "$(printf '%s\n22.1\n' "$ver" | sort -V | head -n 1)" == "22.1" ]]
}
if ! clang_new_enough "$(clang_mm clang 2>/dev/null || true)" && ! clang_new_enough "$(clang_mm clang-22 2>/dev/null || true)"; then
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 60 \
        -o /tmp/llvm.sh https://apt.llvm.org/llvm.sh
    sudo DEBIAN_FRONTEND=noninteractive bash /tmp/llvm.sh 22
fi
if clang_new_enough "$(clang_mm clang-22 2>/dev/null || true)"; then
    host_cc=clang-22
    host_cxx=clang++-22
    if [[ ! -e /usr/lib/llvm-22/lib/libclang.so ]]; then
        export NEEDRESTART_SUSPEND=1
        sudo mkdir -p /etc/needrestart/conf.d
        printf '%s\n' '$nrconf{restart} = '"'"'l'"'"';' | sudo tee /etc/needrestart/conf.d/99-surfos.conf >/dev/null
        printf '%s\n' '$nrconf{override_rc}{qr(^hosted-compute-agent)} = 0;' | sudo tee -a /etc/needrestart/conf.d/99-surfos.conf >/dev/null
        sudo DEBIAN_FRONTEND=noninteractive apt-get install -y libclang-22-dev
    fi
    export LIBCLANG_PATH=/usr/lib/llvm-22/lib
elif clang_new_enough "$(clang_mm clang)"; then
    host_cc=clang
    host_cxx=clang++
else
    echo "RLBox needs Clang 22.1 or newer for the wasm32-wasip1 target" >&2
    exit 1
fi
export CC="${CC:-sccache $host_cc}"
export CXX="${CXX:-sccache $host_cxx}"
export CFLAGS="${CFLAGS:-} -g0"
export CXXFLAGS="${CXXFLAGS:-} -g0"
# sccache refuses to run while CARGO_INCREMENTAL is set.
unset CARGO_INCREMENTAL

"$root/scripts/build-browser.sh"
src="$(find "$work" -mindepth 1 -maxdepth 1 -type d -name 'firefox-*' | head -n 1)"
test -n "$src"
mkdir -p "$src/.cargo"
if [[ ! -f "$src/.cargo/config.toml" ]] || ! grep -q '^incremental' "$src/.cargo/config.toml"; then
    printf '\n%s\n' '[build]' 'incremental = true' >> "$src/.cargo/config.toml"
fi
if ! command -v cbindgen >/dev/null 2>&1; then
    cargo install cbindgen
fi
if [[ -z "${LIBCLANG_PATH:-}" ]]; then
    libclang="$(find /usr/lib/llvm-22 /usr/lib /usr/lib64 -name 'libclang.so*' -print -quit 2>/dev/null || true)"
    if [[ -n "$libclang" ]]; then
        export LIBCLANG_PATH="$(dirname "$libclang")"
    fi
fi
wasi_sysroot="$("$root/scripts/install-wasi-sysroot.sh")"
if [[ ! -f "$wasi_sysroot/include/string.h" || ! -d "$wasi_sysroot/lib/wasm32-wasip1" ]]; then
    echo "WASI sysroot at $wasi_sysroot is incomplete" >&2
    exit 1
fi
cxx_lib="$wasi_sysroot/lib/wasm32-wasip1"
# Firefox builds the RLBox wasm libraries with exceptions off. The eh
# archives need the wasm exception runtime and fail the link. Clang looks
# in this directory before noeh/, so publish the noeh archives here.
for lib in libc++.a libc++abi.a libc++experimental.a; do
    if [[ ! -e "$cxx_lib/noeh/$lib" ]]; then
        echo "WASI noeh library is missing: $cxx_lib/noeh/$lib" >&2
        exit 1
    fi
    ln -sfn "noeh/$lib" "$cxx_lib/$lib"
done
compiler_rt="$(dirname "$wasi_sysroot")/compiler-rt"
builtins="$compiler_rt/wasm32-unknown-wasip1/libclang_rt.builtins.a"
if [[ ! -f "$builtins" ]]; then
    echo "WASI compiler-rt builtins are missing at $builtins" >&2
    exit 1
fi
resource_dir="$("$host_cc" --print-resource-dir)"
sudo mkdir -p "$resource_dir/lib"
sudo cp -a "$compiler_rt/wasm32-unknown-wasip1" "$resource_dir/lib/"
if ! echo 'int main(void){return 0;}' | "$host_cc" --target=wasm32-wasip1 --sysroot="$wasi_sysroot" -x c - -o /tmp/surfos-wasi-link.wasm; then
    echo "Clang cannot link wasm32-wasip1 with the pinned compiler-rt" >&2
    exit 1
fi
rm -f /tmp/surfos-wasi-link.wasm
if ! printf '%s\n' '#include <string>' 'int main(){std::string value("surfos"); return value.empty();}' | "$host_cxx" -std=gnu++20 -fno-exceptions --target=wasm32-wasip1 --sysroot="$wasi_sysroot" -x c++ - -o /tmp/surfos-wasi-cxx.wasm; then
    echo "Clang cannot link wasm32-wasip1 C++ with the pinned sysroot" >&2
    exit 1
fi
rm -f /tmp/surfos-wasi-cxx.wasm
if ! grep -q -- '--with-wasi-sysroot=' "$src/surfos.mozconfig"; then
    printf 'ac_add_options --with-wasi-sysroot=%s\n' "$wasi_sysroot" >> "$src/surfos.mozconfig"
fi
if [[ -n "${LIBCLANG_PATH:-}" ]] && ! grep -q -- '--with-libclang-path=' "$src/surfos.mozconfig"; then
    printf 'ac_add_options --with-libclang-path=%s\n' "$LIBCLANG_PATH" >> "$src/surfos.mozconfig"
fi
echo '#include <string.h>' | "$host_cxx" --target=wasm32-wasip1 --sysroot="$wasi_sysroot" -c -x c++ - -o /tmp/surfos-wasi-check.o
rm -f /tmp/surfos-wasi-check.o
export MOZCONFIG="$src/surfos.mozconfig"
cd "$src"
if [[ ! -x ./mach ]]; then
    echo "mach is missing from the ESR tree" >&2
    exit 1
fi
obj="$src/obj-surfos/dist/bin"
produced=0
slice_minutes="${SURFOS_SLICE_MINUTES:-12}"
if [[ "${SURFOS_ONE_SLICE:-0}" == 1 ]]; then
    stage_count=1
else
    stage_count=6
fi
# dist/bin/surfos-browser is only the launcher stub. It appears before libxul,
# the omnijars, and the RLBox wasm libraries are linked.
engine_ready() {
    [[ -x "$obj/surfos-browser" && -s "$obj/libxul.so" && -s "$obj/browser/omni.ja" ]] || return 1
    local wasm
    wasm="$(find "$obj" -maxdepth 1 -name '*.wasm' -print -quit)"
    [[ -n "$wasm" ]]
}
if engine_ready; then
    echo "compiled browser already present"
    produced=1
    stage_count=0
fi
if [[ "$stage_count" -gt 0 ]]; then
for stage in $(seq 1 "$stage_count"); do
    echo "compile stage ${stage}"
    stage_log="$work/mach-stage-${stage}.log"
    : >"$stage_log"
    set +e
    timeout --signal=TERM --kill-after=30s "${slice_minutes}m" ./mach build >"$stage_log" 2>&1 &
    mach_pid=$!
    while kill -0 "$mach_pid" 2>/dev/null; do
        echo "stage ${stage} still building $(date -u +%H:%M:%S) log=$(wc -l <"$stage_log" 2>/dev/null || echo 0) $(tail -n 1 "$stage_log" 2>/dev/null | cut -c1-140)"
        sleep 30
    done
    wait "$mach_pid"
    code=$?
    set -e
    echo "stage ${stage} exited ${code}"
    tail -n 40 "$stage_log" || true
    if engine_ready; then
        produced=1
        break
    fi
    # mach turns the slice's SIGTERM into exit 143. timeout reports that
    # instead of 124. 137 is the following SIGKILL. Both mean the slice ended.
    if [[ "$code" -ne 0 && "$code" -ne 124 && "$code" -ne 137 && "$code" -ne 143 ]]; then
        echo "mach build failed with ${code}" >&2
        exit "$code"
    fi
    echo "stage ${stage} paused; sccache keeps objects for the next slice"
done
fi

if command -v sccache >/dev/null 2>&1; then
    sccache --show-stats || true
fi

if [[ "$produced" != 1 ]]; then
    if [[ "${SURFOS_ONE_SLICE:-0}" == 1 ]]; then
        echo "slice finished; compiled binary is not ready" >&2
        exit 0
    fi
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
