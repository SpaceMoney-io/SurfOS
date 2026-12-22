#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Verify the pinned ESR tarball, apply the SurfOS overlay, and optionally compile.
# A full Gecko compile is not the default. Set SURFOS_BROWSER_COMPILE=1 to run it.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
lock="$root/browser/ESR.lock"
cache="${SURFOS_ESR_CACHE:-${HOME:-/tmp}/.cache/surfos-esr}"
check=0
if [[ "${1:-}" == "--check" ]]; then
    check=1
fi

eval "$(
python3 - "$lock" <<'PY'
import shlex
import sys
from pathlib import Path

vals = {}
for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    line = line.split("#", 1)[0].strip()
    if not line or "=" not in line:
        continue
    key, value = line.split("=", 1)
    vals[key.strip()] = value.strip().strip('"')
for key in ("version", "source_dir", "archive", "sha256"):
    if key not in vals or not vals[key]:
        raise SystemExit(f"missing {key}")
for key in ("version", "source_dir", "archive", "sha256"):
    print(f"{key}={shlex.quote(vals[key])}")
PY
)"

case "$archive" in
    https://*) ;;
    *) echo "source archive is not https" >&2; exit 1 ;;
esac
case "$source_dir" in
    *..*|*/*|"") echo "source directory is not a single path segment" >&2; exit 1 ;;
esac
test "${#sha256}" -eq 64

mkdir -p "$cache"
tarball="$cache/esr-${version}.tar.xz"
if [[ ! -f "$tarball" ]] || [[ "$(sha256sum "$tarball" | awk '{print $1}')" != "$sha256" ]]; then
    tmp="$(mktemp)"
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 600 \
        -o "$tmp" "$archive"
    got="$(sha256sum "$tmp" | awk '{print $1}')"
    if [[ "$got" != "$sha256" ]]; then
        echo "ESR source checksum mismatch" >&2
        rm -f "$tmp"
        exit 1
    fi
    mv "$tmp" "$tarball"
fi

if [[ -n "${SURFOS_BROWSER_WORK:-}" ]]; then
    work="$SURFOS_BROWSER_WORK"
    mkdir -p "$work"
    own_work=0
else
    work="$(mktemp -d)"
    own_work=1
fi
cleanup() {
    if [[ "$check" == "1" && "$own_work" == "1" && -z "${SURFOS_BROWSER_KEEP:-}" ]]; then
        rm -rf "$work"
    fi
}
trap cleanup EXIT

src="$work/$source_dir"
kept_obj=""
if [[ -d "$src/obj-surfos" && ! -f "$src/browser/moz.configure" ]]; then
    kept_obj="$(mktemp -d)"
    mv "$src/obj-surfos" "$kept_obj/obj-surfos"
    rm -rf "$src"
fi
if [[ -d "$src/obj-surfos" && -f "$src/browser/moz.configure" ]] && grep -q 'MOZ_APP_VENDOR", "SurfOS"' "$src/browser/moz.configure"; then
    echo "reusing patched ESR tree at $src"
else
    tar -xJf "$tarball" -C "$work"
    test -d "$src"
    if [[ -n "$kept_obj" ]]; then
        rm -rf "$src/obj-surfos"
        mv "$kept_obj/obj-surfos" "$src/obj-surfos"
        rm -rf "$kept_obj"
    fi
    cp -a "$root/browser/overlay/browser/branding/surfos" "$src/browser/branding/surfos"
    cp -a "$root/browser/overlay/browser/extensions/surfos" "$src/browser/extensions/surfos"
    cp "$root/browser/mozconfig" "$src/surfos.mozconfig"
    while IFS= read -r patch; do
        [[ -z "$patch" || "$patch" == \#* ]] && continue
        patch -p1 --fuzz=0 --forward --batch -d "$src" < "$root/browser/patches/$patch"
    done < "$root/browser/patches/series"
fi

grep -q 'MOZ_APP_VENDOR", "SurfOS"' "$src/browser/moz.configure"
grep -q 'MOZ_SERVICES_HEALTHREPORT", False' "$src/browser/moz.configure"
grep -q 'MOZ_NORMANDY", False' "$src/browser/moz.configure"
grep -q '"surfos"' "$src/browser/extensions/moz.build"
grep -q 'SurfOS Browser' "$src/browser/branding/surfos/locales/en-US/brand.ftl"
if grep -q -- '--enable-official-branding' "$src/surfos.mozconfig"; then
    echo "official branding is enabled" >&2
    exit 1
fi
if grep -q 'brand-product-name = Firefox' "$src/browser/branding/surfos/locales/en-US/brand.ftl"; then
    echo "product name still uses the upstream trademark" >&2
    exit 1
fi

echo "overlay applied onto ${version} at ${src}"

if [[ "${SURFOS_BROWSER_COMPILE:-0}" != "1" ]]; then
    echo "Gecko was not compiled. A full build does not fit the default CI runner."
    echo "Set SURFOS_BROWSER_COMPILE=1 to run ./mach build. The engine is absent until that finishes."
    exit 0
fi

export MOZCONFIG="$src/surfos.mozconfig"
( cd "$src" && ./mach build )
obj="$src/obj-surfos/dist/bin"
mkdir -p "$obj/distribution/extensions"
cp "$root/browser/policies/policies.json" "$obj/distribution/policies.json"
"$root/scripts/fetch-ublock.sh" "$lock" "$obj/distribution/extensions"
echo "compiled engine under ${obj}"
