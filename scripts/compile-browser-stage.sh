#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Package the pinned Mozilla Firefox ESR Linux x86_64 build as SurfOS Browser.
# Official builds already ship signed libxul and RLBox (wasm2c linked into
# libxul). This script verifies the Mozilla checksum, overlays SurfOS
# branding, policies, and autoconfig, then writes a signed tarball.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
lock="$root/browser/ESR.lock"
cache="${SURFOS_ESR_CACHE:-${HOME:-/tmp}/.cache/surfos-esr}"
work="${SURFOS_BROWSER_WORK:-${RUNNER_TEMP:-/tmp}/surfos-browser-build}"
out="${SURFOS_ENGINE_OUT:-$root/browser/engine}"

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
for key in ("version", "binary_archive", "binary_sha256"):
    if key not in vals or not vals[key]:
        raise SystemExit(f"missing {key}")
for key in ("version", "binary_archive", "binary_sha256"):
    print(f"{key}={shlex.quote(vals[key])}")
PY
)"

case "$binary_archive" in
    https://ftp.mozilla.org/pub/firefox/releases/*/linux-x86_64/en-US/firefox-*.tar.xz) ;;
    *) echo "binary archive is not the official Mozilla Linux x86_64 ESR tarball" >&2; exit 1 ;;
esac
test "${#binary_sha256}" -eq 64

mkdir -p "$cache" "$work" "$out"
tarball="$cache/firefox-${version}-linux-x86_64.tar.xz"
if [[ ! -f "$tarball" ]] || [[ "$(sha256sum "$tarball" | awk '{print $1}')" != "$binary_sha256" ]]; then
    tmp="$(mktemp)"
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 600 \
        -o "$tmp" "$binary_archive"
    got="$(sha256sum "$tmp" | awk '{print $1}')"
    if [[ "$got" != "$binary_sha256" ]]; then
        echo "ESR binary checksum mismatch" >&2
        rm -f "$tmp"
        exit 1
    fi
    mv "$tmp" "$tarball"
fi

sums_url="https://ftp.mozilla.org/pub/firefox/releases/${version}/SHA256SUMS"
sums_tmp="$(mktemp)"
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 120 \
    -o "$sums_tmp" "$sums_url"
if ! grep -F "$binary_sha256" "$sums_tmp" | grep -Fq "linux-x86_64/en-US/firefox-${version}.tar.xz"; then
    echo "pinned binary checksum is not in Mozilla SHA256SUMS" >&2
    rm -f "$sums_tmp"
    exit 1
fi
rm -f "$sums_tmp"

stage="$(mktemp -d "$work/stage.XXXXXX")"
cleanup() {
    rm -rf "$stage"
}
trap cleanup EXIT

tar -xJf "$tarball" -C "$stage"
test -x "$stage/firefox/firefox"
test -x "$stage/firefox/firefox-bin"
test -s "$stage/firefox/libxul.so"
test -s "$stage/firefox/browser/omni.ja"
test -s "$stage/firefox/omni.ja"

python3 - "$stage/firefox" "$root" <<'PY'
import io
import os
import shutil
import struct
import sys
import zipfile
from pathlib import Path

engine = Path(sys.argv[1])
root = Path(sys.argv[2])
brand = root / "browser/overlay/browser/branding/surfos"

def read_jar(path: Path):
    data = path.read_bytes()
    eocd = data.rfind(b"PK\x05\x06")
    if eocd < 0:
        raise SystemExit(f"{path} is not a jar")
    _disk_entries, total_entries, _cd_size, cd_offset = struct.unpack_from("<HHII", data, eocd + 8)
    entries = []
    off = cd_offset
    for _ in range(total_entries):
        if data[off:off + 4] != b"PK\x01\x02":
            raise SystemExit(f"{path} has a broken central directory")
        method = struct.unpack_from("<H", data, off + 10)[0]
        comp_size = struct.unpack_from("<I", data, off + 20)[0]
        namelen, extralen, commentlen = struct.unpack_from("<HHH", data, off + 28)
        local_off = struct.unpack_from("<I", data, off + 42)[0]
        name = data[off + 46:off + 46 + namelen].decode("utf-8")
        blob_off = local_off
        if data[blob_off:blob_off + 4] == b"PK\x03\x04":
            nlen, xlen = struct.unpack_from("<HH", data, blob_off + 26)
            blob_off = blob_off + 30 + nlen + xlen
        blob = data[blob_off:blob_off + comp_size]
        if method == 0:
            payload = blob
        elif method == 8:
            import zlib
            payload = zlib.decompress(blob, -15)
        else:
            raise SystemExit(f"unsupported compression in {path}: {name}")
        entries.append((name, payload))
        off += 46 + namelen + extralen + commentlen
    return entries

def write_jar(path: Path, entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_STORED) as jar:
        for name, payload in entries:
            jar.writestr(name, payload)
    path.write_bytes(buf.getvalue())

def overlay_branding(entries):
    replacements = {
        "localization/en-US/branding/brand.ftl": (brand / "locales/en-US/brand.ftl").read_bytes(),
        "chrome/en-US/locale/branding/brand.properties": (brand / "locales/en-US/brand.properties").read_bytes(),
        "defaults/preferences/firefox-branding.js": (brand / "pref/firefox-branding.js").read_bytes(),
        "chrome/browser/content/branding/aboutDialog.css": (brand / "content/aboutDialog.css").read_bytes(),
        "chrome/browser/content/branding/about-logo.svg": (brand / "content/about-logo.svg").read_bytes(),
        "chrome/browser/content/branding/about-logo.png": (brand / "content/about-logo.png").read_bytes(),
        "chrome/browser/content/branding/about-logo@2x.png": (brand / "content/about-logo@2x.png").read_bytes(),
        "chrome/browser/content/branding/about-logo-private.png": (brand / "content/about-logo-private.png").read_bytes(),
        "chrome/browser/content/branding/about-logo-private@2x.png": (brand / "content/about-logo-private@2x.png").read_bytes(),
        "chrome/browser/content/branding/about-wordmark.svg": (brand / "content/about-wordmark.svg").read_bytes(),
        "chrome/browser/content/branding/about.png": (brand / "content/about.png").read_bytes(),
        "chrome/browser/content/branding/document.ico": (brand / "document.ico").read_bytes(),
        "chrome/browser/content/branding/document_pdf.svg": (brand / "content/document_pdf.svg").read_bytes(),
        "chrome/browser/content/branding/firefox-wordmark.svg": (brand / "content/firefox-wordmark.svg").read_bytes(),
        "chrome/browser/content/branding/icon16.png": (brand / "default16.png").read_bytes(),
        "chrome/browser/content/branding/icon32.png": (brand / "default32.png").read_bytes(),
        "chrome/browser/content/branding/icon48.png": (brand / "default48.png").read_bytes(),
        "chrome/browser/content/branding/icon64.png": (brand / "default64.png").read_bytes(),
        "chrome/browser/content/branding/icon128.png": (brand / "default128.png").read_bytes(),
    }
    about_xhtml = {
        'href="https://www.mozilla.org/?utm_source=firefox-browser&#38;utm_medium=firefox-desktop&#38;utm_campaign=about-dialog" data-l10n-name="community-exp-mozillaLink"':
            'href="about:credits" data-l10n-name="community-exp-mozillaLink"',
        'href="https://www.mozilla.org/?utm_source=firefox-browser&#38;utm_medium=firefox-desktop&#38;utm_campaign=about-dialog" data-l10n-name="community-mozillaLink"':
            'href="about:credits" data-l10n-name="community-mozillaLink"',
        'href="https://foundation.mozilla.org/?form=firefox-about" data-l10n-name="helpus-donateLink"':
            'href="about:license" data-l10n-name="helpus-donateLink"',
        'href="https://www.mozilla.org/contribute/?utm_source=firefox-browser&#38;utm_medium=firefox-desktop&#38;utm_campaign=about-dialog" data-l10n-name="helpus-getInvolvedLink"':
            'href="about:license" data-l10n-name="helpus-getInvolvedLink"',
        'href="https://www.mozilla.org/about/legal/terms/firefox/" data-l10n-id="bottom-links-terms"':
            'href="about:license" data-l10n-id="bottom-links-terms"',
        'href="https://www.mozilla.org/privacy/firefox/?utm_source=firefox-browser&#38;utm_medium=firefox-desktop&#38;utm_campaign=about-dialog" data-l10n-id="bottom-links-privacy"':
            'href="about:license" data-l10n-id="bottom-links-privacy"',
    }
    about_ftl = {
        "community-exp = <label data-l10n-name=\"community-exp-mozillaLink\">{ -vendor-short-name }</label> is a <label data-l10n-name=\"community-exp-creditsLink\">global community</label> working together to keep the Web open, public and accessible to all.":
            "community-exp = <label data-l10n-name=\"community-exp-mozillaLink\">{ -vendor-short-name }</label> ships this browser. The engine is Gecko from Firefox ESR, <label data-l10n-name=\"community-exp-creditsLink\">modified under its public license</label>.",
        "community-2 = { -brand-short-name } is designed by <label data-l10n-name=\"community-mozillaLink\">{ -vendor-short-name }</label>, a <label data-l10n-name=\"community-creditsLink\">global community</label> working together to keep the Web open, public and accessible to all.":
            "community-2 = { -brand-short-name } is a SurfOS build of the Gecko engine from Firefox ESR. It is not affiliated with the upstream publisher. <label data-l10n-name=\"community-mozillaLink\">Source changes</label> ship with the <label data-l10n-name=\"community-creditsLink\">image</label>.",
        "helpus = Want to help? <label data-l10n-name=\"helpus-donateLink\">Make a donation</label> or <label data-l10n-name=\"helpus-getInvolvedLink\">get involved!</label>":
            "helpus = Security updates arrive with the signed system image. <label data-l10n-name=\"helpus-donateLink\">Read the license</label> or <label data-l10n-name=\"helpus-getInvolvedLink\">read the source notice</label>",
    }
    out = []
    seen = set()
    for name, payload in entries:
        if name in replacements:
            payload = replacements[name]
            seen.add(name)
        elif name == "chrome/browser/content/browser/aboutDialog.xhtml":
            text = payload.decode("utf-8")
            for old, new in about_xhtml.items():
                if old not in text:
                    raise SystemExit(f"about dialog is missing expected markup: {old}")
                text = text.replace(old, new)
            payload = text.encode("utf-8")
        elif name == "localization/en-US/browser/aboutDialog.ftl":
            text = payload.decode("utf-8")
            for old, new in about_ftl.items():
                if old not in text:
                    raise SystemExit(f"about dialog strings are missing expected text: {old}")
                text = text.replace(old, new)
            payload = text.encode("utf-8")
        out.append((name, payload))
    missing = [name for name in replacements if name not in seen]
    if missing:
        raise SystemExit("branding files missing from omni.ja: " + ", ".join(missing))
    return out

omni = engine / "browser/omni.ja"
write_jar(omni, overlay_branding(read_jar(omni)))

for size in (16, 32, 48, 64, 128):
    src = brand / f"default{size}.png"
    dest = engine / f"browser/chrome/icons/default/default{size}.png"
    shutil.copyfile(src, dest)

# The official launcher execs "<name>-bin" next to itself.
shutil.copy2(engine / "firefox", engine / "surfos-browser")
shutil.copy2(engine / "firefox-bin", engine / "surfos-browser-bin")
os.chmod(engine / "surfos-browser", 0o755)
os.chmod(engine / "surfos-browser-bin", 0o755)

libxul = (engine / "libxul.so").read_bytes()
for needle in (
    b"rlbox_wasm2c_expat",
    b"rlbox_wasm2c_graphite",
    b"rlbox_wasm2c_ogg",
    b"rlbox_wasm2c_woff2",
    b"\x00asm",
):
    if needle not in libxul:
        raise SystemExit(f"RLBox evidence missing from libxul: {needle!r}")

brand_ftl = None
with zipfile.ZipFile(omni) as jar:
    brand_ftl = jar.read("localization/en-US/branding/brand.ftl").decode("utf-8")
    if b"SurfOS Browser" not in jar.read("chrome/en-US/locale/branding/brand.properties"):
        raise SystemExit("brand.properties was not overlaid")
if "-brand-product-name = SurfOS Browser" not in brand_ftl:
    raise SystemExit("omni.ja branding is not SurfOS Browser")
if "-brand-product-name = Firefox" in brand_ftl:
    raise SystemExit("omni.ja still uses the upstream product name")
print("overlay applied to official ESR")
PY

install -d "$stage/firefox/defaults/pref" "$stage/firefox/distribution" "$stage/firefox/browser/defaults/preferences"
install -m 0644 "$root/browser/policies/policies.json" "$stage/firefox/distribution/policies.json"
cat > "$stage/firefox/distribution/distribution.ini" <<'EOF'
[Global]
id=org.surfos.browser
version=1.0
about=SurfOS Browser
EOF
cat > "$stage/firefox/defaults/pref/autoconfig.js" <<'EOF'
pref("general.config.filename", "surfos.cfg");
pref("general.config.obscure_value", 0);
pref("general.config.sandbox_enabled", false);
EOF
cat > "$stage/firefox/surfos.cfg" <<'EOF'
// SurfOS Browser locked preferences. Do not remove the comment on line 1.
lockPref("dom.security.https_only_mode", true);
lockPref("dom.security.https_only_mode_pbm", true);
lockPref("privacy.fingerprintingProtection", true);
lockPref("privacy.trackingprotection.fingerprinting.enabled", true);
lockPref("browser.contentblocking.category", "strict");
lockPref("security.sandbox.content.level", 4);
lockPref("fission.autostart", true);
lockPref("media.peerconnection.ice.default_address_only", true);
lockPref("media.peerconnection.ice.no_host", true);
lockPref("xpinstall.signatures.required", true);
lockPref("app.update.enabled", false);
lockPref("app.update.auto", false);
lockPref("toolkit.telemetry.enabled", false);
lockPref("datareporting.healthreport.uploadEnabled", false);
lockPref("browser.startup.homepage", "file:///usr/share/surfos/browser/source/start.html");
lockPref("browser.startup.page", 1);
lockPref("browser.aboutwelcome.enabled", false);
lockPref("startup.homepage_welcome_url", "");
lockPref("startup.homepage_override_url", "");
lockPref("browser.newtabpage.enabled", false);
EOF
install -m 0644 "$root/browser/overlay/browser/branding/surfos/pref/firefox-branding.js" \
    "$stage/firefox/browser/defaults/preferences/firefox-branding.js"

pack="$(mktemp -d)"
mkdir -p "$pack/lib"
cp -a "$stage/firefox/." "$pack/lib/"
tar -C "$pack" -cJf "$out/surfos-browser.tar.xz" lib
rm -rf "$pack"

python3 - "$out/surfos-browser.tar.xz" <<'PY'
import io
import sys
import tarfile
import zipfile

path = sys.argv[1]
with tarfile.open(path, "r:xz") as tar:
    names = set(tar.getnames())
    required = {
        "lib/surfos-browser",
        "lib/surfos-browser-bin",
        "lib/libxul.so",
        "lib/browser/omni.ja",
        "lib/omni.ja",
        "lib/distribution/policies.json",
        "lib/surfos.cfg",
    }
    missing = sorted(required - names)
    if missing:
        raise SystemExit("engine package is missing: " + ", ".join(missing))
    libxul = tar.extractfile("lib/libxul.so").read()
    for needle in (b"rlbox_wasm2c_expat", b"rlbox_wasm2c_graphite", b"rlbox_wasm2c_ogg", b"rlbox_wasm2c_woff2", b"\x00asm"):
        if needle not in libxul:
            raise SystemExit("packaged libxul is missing RLBox")
    omni = tar.extractfile("lib/browser/omni.ja").read()
    with zipfile.ZipFile(io.BytesIO(omni)) as jar:
        brand = jar.read("localization/en-US/branding/brand.ftl").decode("utf-8")
    if "-brand-product-name = SurfOS Browser" not in brand:
        raise SystemExit("packaged omni.ja is missing SurfOS branding")
print("engine package verified")
PY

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
