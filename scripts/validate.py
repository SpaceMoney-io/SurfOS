#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Static checks for the SurfOS tree. No network and no image build."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

BANNED = re.compile(
    r"\b("
    r"microsoft|windows|segoe|tahoma|calibri|verdana|consolas|cambria|"
    r"candara|constantia|corbel|photoshop|illustrator|indesign|acrobat|"
    r"premiere|lightroom|firefox|thunderbird|libreoffice|cortana|"
    r"onedrive|powerpoint|wordpad|miami"
    r")\b",
    re.IGNORECASE,
)

ALLOW_PREFIXES = (
    "docs/APP_MAP.md",
    "docs/INSTALL.md",
    "docs/INSTALLER.md",
    "docs/FIRMWARE.md",
    "docs/USB.md",
    "components/crates/surfos-installer/",
    "components/crates/surfos-installer-gui/",
    "THIRD_PARTY_LICENSES",
    "apps/",
    "browser/",
    "docs/BROWSER.md",
    "components/crates/surfos-browser/",
    "scripts/build-browser.sh",
    "scripts/check-esr-update.sh",
    "scripts/fetch-ublock.sh",
    "scripts/install-browser-engine.sh",
    "scripts/compile-browser-stage.sh",
    ".github/workflows/browser-build.yml",
    ".github/workflows/esr-watch.yml",
    "LICENSE-APACHE",
    "LICENSE-GPL",
)

SECRET = re.compile(
    r"BEGIN (?:OPENSSH |RSA |EC )?PRIVATE KEY|AKIA[0-9A-Z]{16}|rootpw --plaintext"
)

TEXT_SUFFIXES = {
    ".md",
    ".toml",
    ".json",
    ".desktop",
    ".conf",
    ".rules",
    ".service",
    ".timer",
    ".preset",
    ".sh",
    ".py",
    ".qml",
    ".svg",
    ".colors",
    ".ks",
    ".ini",
    ".xcu",
    ".yml",
    ".yaml",
    ".css",
    ".theme",
    ".txt",
    "",
}


def allowed(path: Path) -> bool:
    rel = path.relative_to(ROOT).as_posix()
    return rel.startswith(ALLOW_PREFIXES) or rel in ALLOW_PREFIXES


def main() -> int:
    errors: list[str] = []
    for path in ROOT.rglob("*"):
        if not path.is_file():
            continue
        rel = path.relative_to(ROOT).as_posix()
        if rel.startswith((".git/", "components/target/", "target/")):
            continue
        if rel == "scripts/validate.py":
            continue
        if path.name.endswith((".priv", ".pem")) or path.name in {"id_ed25519", "id_ed25519.pub"}:
            errors.append(f"secret-like file: {rel}")
            continue
        if path.suffix.lower() in {".png", ".wav"} or "cursors/" in rel:
            data = path.read_bytes()[:16]
            if path.suffix == ".png" and not data.startswith(b"\x89PNG"):
                errors.append(f"bad png: {rel}")
            if path.suffix == ".wav" and not data.startswith(b"RIFF"):
                errors.append(f"bad wav: {rel}")
            if "/cursors/" in rel and path.name != "index.theme" and not data.startswith(b"Xcur"):
                errors.append(f"bad cursor: {rel}")
            continue
        if path.suffix not in TEXT_SUFFIXES and path.name not in {
            "Containerfile",
            "LICENSE",
            "LICENSE-APACHE",
            "LICENSE-GPL",
            "THIRD_PARTY_LICENSES",
        }:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeError:
            continue
        if SECRET.search(text):
            errors.append(f"secret marker: {rel}")
        if not allowed(path) and (match := BANNED.search(text)):
            errors.append(f"banned term {match.group(0)!r} in {rel}")

    catalog = json.loads((ROOT / "apps/catalog.json").read_text(encoding="utf-8"))
    if catalog.get("version") != 1 or len(catalog.get("apps", [])) < 20:
        errors.append("catalog is incomplete")
    names = {app["name"] for app in catalog["apps"]}
    for required in (
        "Quill",
        "Abacus",
        "Deck",
        "SurfOS Browser",
        "Gull",
        "Breakwater",
        "Harbor",
        "Helm",
    ):
        if required not in names:
            errors.append(f"catalog missing {required}")

    if (ROOT / "os/etc/sddm.conf.d/20-ci-autologin.conf").exists():
        errors.append("CI autologin must not ship in the release tree")
    live_unit = (ROOT / "os/usr/lib/systemd/system/surfos-live.service").read_text(encoding="utf-8")
    if any(line.startswith("Conflicts=") for line in live_unit.splitlines()):
        errors.append("live installer must not conflict with the display manager")
    if "ConditionKernelCommandLine=surfos.live" not in live_unit:
        errors.append("live installer must stay off installed boots")
    build = (ROOT / ".github/workflows/browser-build.yml").read_text(encoding="utf-8")
    if "slice: [1, 2, 3" in build or "SURFOS_SLICE_MINUTES" in build:
        errors.append("browser packaging must not slice a from-source Gecko compile")
    if "scripts/compile-browser-stage.sh" not in build:
        errors.append("browser packaging must run the pinned engine packager")
    if "tar -tJf" in build and "grep -q" in build:
        errors.append("engine verification must not pipe tar into grep -q")
    compile_stage = (ROOT / "scripts/compile-browser-stage.sh").read_text(encoding="utf-8")
    if "binary_sha256" not in compile_stage or "ftp.mozilla.org/pub/firefox/releases" not in compile_stage:
        errors.append("engine packaging must verify the official Mozilla ESR binary pin")
    if "libxul.so" not in compile_stage or "browser/omni.ja" not in compile_stage:
        errors.append("the engine package must contain libxul and the browser omnijar")
    if "rlbox_wasm2c_expat" not in compile_stage or "rlbox_wasm2c_graphite" not in compile_stage:
        errors.append("the engine package must verify RLBox in libxul")
    if "SurfOS Browser" not in compile_stage:
        errors.append("the engine package must overlay SurfOS branding")
    if "--disable-wasm-sandboxed-libraries" in (ROOT / "browser/mozconfig").read_text(encoding="utf-8"):
        errors.append("RLBox must stay enabled")
    if "SURFOS_CI_SCREENS=0" not in (ROOT / "os/Containerfile").read_text(encoding="utf-8"):
        errors.append("CI screenshot mode must default off")

    lock = (ROOT / "os/usr/share/surfos/aibot.lock").read_text(encoding="utf-8")
    if "9ba87dd461a5d7513d698900f2ce6123183efa33" not in lock:
        errors.append("AI-Bot pin is missing")
    if "01b009533e5b25bfd9289391cd60df1d7af67cfadc0bee199cf3a0e26e3b9a23" not in lock:
        errors.append("AI-Bot checksum is missing")

    crest = ROOT / "themes/share/surfos/styles/crest/manifest.toml"
    lumen = ROOT / "themes/share/surfos/styles/lumen/manifest.toml"
    drift = ROOT / "themes/share/surfos/styles/drift/SCAFFOLD"
    if not crest.is_file() or not lumen.is_file() or not drift.is_file():
        errors.append("theme tree is incomplete")

    usb_ks = (ROOT / "os/installer/usb.ks").read_text(encoding="utf-8")
    if "clearpart" in usb_ks or "zerombr" in usb_ks:
        errors.append("shipped installer kickstart wipes before confirmation")
    release = (ROOT / ".github/workflows/release-iso.yml").read_text(encoding="utf-8")
    if "SURFOS_CI_INSTALL=1" in release or "ci-unattended" in release:
        errors.append("release workflow builds the CI-only installer")
    container = (ROOT / "os/Containerfile").read_text(encoding="utf-8")
    if 'ARG SURFOS_CI_INSTALL=0' not in container:
        errors.append("CI install marker must default off")
    if 'if [ "$SURFOS_CI_INSTALL" = "1" ]' not in container:
        errors.append("CI install marker must be conditional")
    lock = (ROOT / "browser/ESR.lock").read_text(encoding="utf-8")
    if "153.9.0esr" not in lock:
        errors.append("browser ESR pin is missing")
    if "ddfc6ee6a3c1ee1af70630a09e1273325dfaec3de3ee42dd56e0c5397b04fd56" not in lock:
        errors.append("browser source checksum is missing")
    if "59d3245692ab4522bac50a8fe06d55e5783f95fe0bae9416bc93b113d3d8bc99" not in lock:
        errors.append("browser binary checksum is missing")
    if "linux-x86_64/en-US/firefox-153.9.0esr.tar.xz" not in lock:
        errors.append("browser binary pin is missing")
    if "5ffd52b863d5a02a639423e90252f7a7f8866c5599e360970f4d1f69dfc4b74a" not in lock:
        errors.append("content blocker checksum is missing")
    brand = (ROOT / "browser/overlay/browser/branding/surfos/locales/en-US/brand.ftl").read_text(
        encoding="utf-8"
    )
    if "-brand-product-name = SurfOS Browser" not in brand:
        errors.append("browser product name is missing")
    if "-brand-product-name = Firefox" in brand or "-vendor-short-name = Mozilla" in brand:
        errors.append("browser branding still uses an upstream trademark as its name")
    mozconfig = (ROOT / "browser/mozconfig").read_text(encoding="utf-8")
    if "--enable-official-branding" in mozconfig or "browser/branding/official" in mozconfig:
        errors.append("official branding is enabled")
    if "--disable-updater" not in mozconfig or "--disable-crashreporter" not in mozconfig:
        errors.append("browser mozconfig does not disable updater and crash reports")
    if "MOZ_TELEMETRY_REPORTING=" in mozconfig:
        errors.append("telemetry switch must not be assigned in mozconfig")
    if "--without-wasm-sandboxed-libraries" in mozconfig:
        errors.append("wasm library sandbox must stay enabled")
    wasi_lock = (ROOT / "browser/wasi-sysroot.lock").read_text(encoding="utf-8")
    if "44eae14c5093874a6f1166107a78ee07422dfd054ba9be3d13763852eab2b3e5" not in wasi_lock:
        errors.append("WASI sysroot pin is missing")
    if "3c0d73943ef0404621f9ed15fde5d954f3b984c594bf8e8ba30c15633501fd85" not in wasi_lock:
        errors.append("WASI compiler-rt pin is missing")
    night = (ROOT / "browser/themes/nightwave/userChrome.css").read_text(encoding="utf-8")
    if "#00E5FF" not in night or "#FF2E88" not in night or "#000000" not in night:
        errors.append("Nightwave browser theme is incomplete")
    start = (ROOT / "browser/start.html").read_text(encoding="utf-8")
    if "SURFOS" not in start or "d4784e" not in start:
        errors.append("SurfOS start page is missing its splash")
    if "Firefox" in start or "Mozilla" in start:
        errors.append("SurfOS start page shows an upstream name")
    fallback = (ROOT / "browser/fallback.html").read_text(encoding="utf-8")
    if "start.html" not in fallback or "Firefox" in fallback or "Mozilla" in fallback:
        errors.append("fallback page still shows an upstream name")
    engine_lock = (ROOT / "browser/engine.lock").read_text(encoding="utf-8")
    if 'mode = "fallback"' not in engine_lock and "sha256" not in engine_lock:
        errors.append("engine lock has neither a fallback mode nor a pin")

    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"validated {ROOT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
