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
    for required in ("Quill", "Abacus", "Deck", "Marlin", "Gull", "Breakwater", "Harbor", "Helm"):
        if required not in names:
            errors.append(f"catalog missing {required}")

    if (ROOT / "os/etc/sddm.conf.d/20-ci-autologin.conf").exists():
        errors.append("CI autologin must not ship in the release tree")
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

    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"validated {ROOT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
