#!/usr/bin/surfos/aibot-venv/bin/python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Enroll the logged-in person as AI-Bot's only owner.

The passphrase is read from the terminal, not from the command line.
A second account is refused when any other home already has a marker.
"""

from __future__ import annotations

import getpass
import os
import sys
from pathlib import Path

from aibot.config import load_settings
from aibot.owner import OwnerError
from aibot.runtime import Runtime
from aibot.vault import VaultError


def homes() -> list[Path]:
    found: list[Path] = []
    for base in (Path("/home"), Path("/var/home")):
        if not base.is_dir():
            continue
        for entry in base.iterdir():
            if entry.is_dir():
                found.append(entry)
    return found


def main() -> int:
    me = Path.home()
    for home in homes():
        marker = home / ".local/share/surfos/aibot/ENROLLED"
        if marker.is_file() and home != me:
            print(f"AI-Bot is already owned by {home.name}.", file=sys.stderr)
            return 3
    data = me / ".local/share/surfos/aibot"
    data.mkdir(parents=True, mode=0o700, exist_ok=True)
    os.environ["AIBOT_DATA_DIR"] = str(data)
    os.environ["AIBOT_WORKSPACE"] = str(me / ".local/share/surfos/aibot-workspace")
    os.environ["AIBOT_HOST"] = "127.0.0.1"
    os.environ["AIBOT_EXPOSE"] = "0"
    os.environ["AIBOT_PERMISSION_MODE"] = "confirm"
    os.environ["AIBOT_ALLOW_SELF_MODIFY"] = "0"
    os.environ["AIBOT_CONFIG"] = str(data / "missing.yaml")
    settings = load_settings()
    runtime = Runtime(settings)
    try:
        if runtime.owner.status().get("enrolled"):
            print("This install already has an owner.")
            return 0
        name = input("Your name: ").strip()
        passphrase = getpass.getpass("Passphrase (12 or more characters): ")
        result = runtime.owner.enroll(display_name=name, passphrase=passphrase, enable_totp=False)
        if not runtime.vault.exists():
            runtime.vault.initialize(passphrase)
    except (OwnerError, VaultError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    finally:
        runtime.close()
    marker = data / "ENROLLED"
    marker.write_text(result["display_name"] + "\n", encoding="utf-8")
    marker.chmod(0o600)
    print(f"Enrolled {result['display_name']}. The agent listens on 127.0.0.1 only.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
