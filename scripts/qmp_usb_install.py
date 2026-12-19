#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Boot a SurfOS installer ISO and save QMP screenshots.

The unattended install is only attempted when --ci-install is passed. That
flag supplies fw_cfg values. A release ISO has no unattended kickstart, so
those values do nothing there.
"""

from __future__ import annotations

import json
import os
import shutil
import socket
import struct
import subprocess
import time
import zlib
from pathlib import Path


def ppm_to_png(ppm: Path, png: Path) -> None:
    data = ppm.read_bytes()
    if not data.startswith(b"P6"):
        raise SystemExit(f"{ppm} is not a binary PPM")
    _header, _, rest = data.partition(b"\n")
    parts: list[bytes] = []
    body = rest
    while len(parts) < 3:
        line, _, body = body.partition(b"\n")
        if line.startswith(b"#") or not line:
            continue
        parts.extend(line.split())
    width, height, depth = int(parts[0]), int(parts[1]), int(parts[2])
    if depth != 255:
        raise SystemExit(f"unsupported PPM depth {depth}")
    need = width * height * 3
    pixels = body[:need]
    raw = bytearray()
    stride = width * 3
    for row in range(height):
        raw.append(0)
        raw.extend(pixels[row * stride : (row + 1) * stride])
    compressed = zlib.compress(bytes(raw), 9)

    def chunk(tag: bytes, content: bytes) -> bytes:
        return (
            struct.pack(">I", len(content))
            + tag
            + content
            + struct.pack(">I", zlib.crc32(tag + content) & 0xFFFFFFFF)
        )

    png.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", compressed)
        + chunk(b"IEND", b"")
    )


class Qmp:
    def __init__(self, sock: socket.socket) -> None:
        self.sock = sock
        self.buf = b""

    def read(self) -> dict:
        while b"\n" not in self.buf:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise SystemExit("QMP closed")
            self.buf += chunk
        line, _, self.buf = self.buf.partition(b"\n")
        return json.loads(line.decode())

    def command(self, execute: str, arguments: dict | None = None) -> dict:
        payload: dict = {"execute": execute}
        if arguments:
            payload["arguments"] = arguments
        self.sock.sendall(json.dumps(payload).encode() + b"\n")
        while True:
            message = self.read()
            if "return" in message or "error" in message:
                if "error" in message:
                    raise SystemExit(f"QMP {execute} failed: {message['error']}")
                return message


def connect(path: Path, deadline: float) -> Qmp:
    while time.time() < deadline:
        try:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.connect(str(path))
            sock.settimeout(60)
            client = Qmp(sock)
            client.read()
            client.command("qmp_capabilities")
            return client
        except (FileNotFoundError, ConnectionRefusedError, OSError):
            time.sleep(0.2)
    raise SystemExit("QMP socket did not come up")


BOOT_MARKERS = (
    "getenforce=Enforcing",
    "unlabeled=none",
    "restorecon=none",
    "bootc-ref=ghcr.io/spacemoney-io/surfos",
    "policy=policy-enforcing",
    "boot-title=SurfOS",
    "SURFOS-BOOT-OK",
)


def print_boot_checks(chunk: bytes) -> None:
    print("first-boot checks:")
    for raw in chunk.splitlines():
        line = raw.decode("utf-8", "replace")
        if any(
            token in line
            for token in (
                "getenforce=",
                "unlabeled=",
                "restorecon=",
                "bootc-ref=",
                "policy=",
                "boot-title=",
                "SURFOS-BOOT",
                "image: ghcr.io/spacemoney-io/surfos",
            )
        ):
            print(line)


def require_boot_checks(chunk: bytes) -> None:
    text = chunk.decode("utf-8", "replace")
    missing = [marker for marker in BOOT_MARKERS if marker not in text]
    if missing:
        raise SystemExit("first-boot checks missing: " + ", ".join(missing))


def ocr_png(png: Path) -> str:
    if shutil.which("tesseract") is None:
        return ""
    result = subprocess.run(
        ["tesseract", str(png), "stdout", "--psm", "6"],
        check=False,
        capture_output=True,
        text=True,
    )
    return result.stdout


def capture_menu(
    client: Qmp,
    serial: Path,
    work: Path,
    shots: Path,
    name: str,
    expect: str,
    reject: str,
    seconds: float,
) -> None:
    deadline = time.time() + seconds
    serial_from = len(serial.read_bytes())
    while time.time() < deadline:
        fresh = serial.read_bytes()[serial_from:].decode("utf-8", "replace")
        if reject and reject in fresh:
            shot(client, work, shots, name)
            raise SystemExit(f"{name} still shows {reject}\n{fresh[-2000:]}")
        if expect in fresh:
            shot(client, work, shots, name)
            print(f"{name}: found {expect}")
            return
        time.sleep(0.2)
    fresh = serial.read_bytes()[serial_from:].decode("utf-8", "replace")
    shot(client, work, shots, name)
    raise SystemExit(f"{name} did not show {expect}\n{fresh[-2000:]}")


def shot(client: Qmp, work: Path, dest: Path, name: str) -> None:
    ppm = work / f"{name}.ppm"
    png = dest / f"{name}.png"
    ppm.unlink(missing_ok=True)
    client.command("screendump", {"filename": str(ppm)})
    deadline = time.time() + 10
    while not ppm.exists() and time.time() < deadline:
        time.sleep(0.1)
    ppm_to_png(ppm, png)
    extra = Path(os.environ.get("SURFOS_USB_ARTIFACTS", "/opt/cursor/artifacts/surfos-usb"))
    extra.mkdir(parents=True, exist_ok=True)
    shutil.copy2(png, extra / png.name)
    print(f"screenshot {png}")


def firmware(kind: str) -> tuple[Path, Path] | None:
    pairs = {
        "uefi": [
            ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
            ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
        ],
        "uefi-sb": [
            (
                os.environ.get("SURFOS_OVMF_CODE", ""),
                os.environ.get("SURFOS_OVMF_VARS", ""),
            ),
            ("/usr/share/OVMF/OVMF_CODE_4M.ms.fd", "/usr/share/OVMF/OVMF_VARS_4M.ms.fd"),
            ("/usr/share/OVMF/OVMF_CODE.secboot.fd", "/usr/share/OVMF/OVMF_VARS.secboot.fd"),
        ],
    }
    if kind == "bios":
        return None
    for code, vars_ in pairs[kind]:
        if Path(code).is_file() and Path(vars_).is_file():
            return Path(code), Path(vars_)
    raise SystemExit(f"firmware files for {kind} were not found")


def assert_hybrid(iso: Path) -> None:
    blob = iso.read_bytes()[: 32 * 1024 * 1024]
    if blob[0x8001:0x8006] != b"CD001" and b"CD001" not in blob[:0x10000]:
        raise SystemExit(f"{iso} is not an ISO 9660 image")
    if blob[510:512] != b"\x55\xaa":
        raise SystemExit(f"{iso} has no hybrid boot signature")
    if b"EFI" not in blob:
        raise SystemExit(f"{iso} has no EFI boot image in the first 32 MiB")


def main() -> None:
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--iso", type=Path, required=True)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--shots", type=Path, required=True)
    parser.add_argument("--firmware", choices=("uefi", "uefi-sb", "bios"), required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--ci-install", action="store_true")
    parser.add_argument("--passphrase", default="")
    parser.add_argument("--account", default="surfer")
    parser.add_argument("--target-disk", default="vda")
    parser.add_argument("--banner-seconds", type=int, default=600)
    parser.add_argument("--install-seconds", type=int, default=5400)
    args = parser.parse_args()

    if not args.iso.is_file():
        raise SystemExit(f"ISO is missing: {args.iso}")
    assert_hybrid(args.iso)
    args.work.mkdir(parents=True, exist_ok=True)
    args.shots.mkdir(parents=True, exist_ok=True)
    if not args.disk.exists():
        subprocess.run(
            ["qemu-img", "create", "-f", "qcow2", str(args.disk), "48G"],
            check=True,
        )
    serial = args.work / f"{args.name}.serial"
    serial.write_bytes(b"")
    qmp_path = args.work / f"{args.name}.qmp"
    qmp_path.unlink(missing_ok=True)
    if os.environ.get("SURFOS_REQUIRE_KVM") == "1" and not Path("/dev/kvm").exists():
        raise SystemExit("KVM is required and /dev/kvm is missing")
    # The Secure Boot firmware build faults unless SMM is on.
    machine_type = "q35,smm=on" if args.firmware == "uefi-sb" else "q35"
    machine = ["-machine", machine_type]
    if Path("/dev/kvm").exists():
        machine += ["-enable-kvm", "-cpu", "host"]
    else:
        machine += ["-cpu", "qemu64"]
    cmd = [
        "qemu-system-x86_64",
        *machine,
        "-m",
        "6144",
        "-smp",
        "2",
        "-display",
        "none",
        "-vga",
        "std",
        "-serial",
        f"file:{serial}",
        "-qmp",
        f"unix:{qmp_path},server,nowait",
        "-netdev",
        "user,id=n0",
        "-device",
        "virtio-net-pci,netdev=n0",
        "-drive",
        f"file={args.disk},if=none,id=hd,format=qcow2",
        "-device",
        "virtio-blk-pci,drive=hd,bootindex=2",
        "-drive",
        f"file={args.iso},if=none,id=cd,format=raw",
        "-device",
        "qemu-xhci,id=xhci",
        "-device",
        "usb-storage,bus=xhci.0,drive=cd,id=cd0,bootindex=1,removable=on",
    ]
    fw = firmware(args.firmware)
    if fw is not None:
        code, vars_src = fw
        vars_dst = args.work / f"{args.name}.vars.fd"
        shutil.copyfile(vars_src, vars_dst)
        if args.firmware == "uefi-sb":
            cmd += [
                "-global",
                "driver=cfi.pflash01,property=secure,value=on",
                "-global",
                "ICH9-LPC.disable_s3=1",
            ]
        cmd += [
            "-drive",
            f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive",
            f"if=pflash,format=raw,file={vars_dst}",
        ]
    if args.ci_install:
        if not args.passphrase:
            raise SystemExit("CI install needs a passphrase")
        cmd += [
            "-fw_cfg",
            "name=opt/surfos/go,string=1",
            "-fw_cfg",
            f"name=opt/surfos/user,string={args.account}",
            "-fw_cfg",
            f"name=opt/surfos/pass,string={args.passphrase}",
            "-fw_cfg",
            f"name=opt/surfos/disk,string={args.target_disk}",
        ]
    proc = subprocess.Popen(cmd)
    try:
        client = connect(qmp_path, time.time() + 30)
        capture_menu(
            client,
            serial,
            args.work,
            args.shots,
            f"{args.name}-usb-menu",
            "*Install SurfOS",
            "Fedora Linux",
            45,
        )
        deadline = time.time() + args.banner_seconds
        seen = False
        while time.time() < deadline:
            text = serial.read_bytes()
            if b"usbguard=failed" in text:
                tail = text[-4000:].decode("utf-8", "replace")
                raise SystemExit(f"{args.name} usbguard failed on the live installer\n{tail}")
            if b"live-usb=blocked" in text:
                tail = text[-4000:].decode("utf-8", "replace")
                raise SystemExit(f"{args.name} usbguard blocked the live boot USB\n{tail}")
            if b"SurfOS installer" in text and b"usbguard=active" in text and b"live-usb=ok" in text:
                seen = True
                break
            time.sleep(2)
        if not seen:
            tail = serial.read_bytes()[-4000:].decode("utf-8", "replace")
            raise SystemExit(f"{args.name} did not reach the installer\n{tail}")
        time.sleep(2)
        shot(client, args.work, args.shots, args.name)
        print("live usbguard:")
        for raw in serial.read_bytes().splitlines():
            line = raw.decode("utf-8", "replace")
            if "usbguard" in line.lower() or line.startswith("usbguard="):
                print(line)
        if not args.ci_install:
            return
        deadline = time.time() + args.install_seconds
        progress = False
        while time.time() < deadline:
            text = serial.read_bytes()
            if not progress and b"Installing the signed image" in text:
                shot(client, args.work, args.shots, f"{args.name}-progress")
                progress = True
            if b"SURFOS-INSTALL-OK" in text:
                shot(client, args.work, args.shots, f"{args.name}-installed")
                break
            if b"SQUASHFS error" in text or b"SURFOS-INSTALL-FAIL" in text or b"deployment is missing" in text:
                tail = text[-4000:].decode("utf-8", "replace")
                raise SystemExit(f"installer failed\n{tail}")
            time.sleep(5)
        else:
            tail = serial.read_bytes()[-4000:].decode("utf-8", "replace")
            raise SystemExit(f"install did not finish\n{tail}")
        removed = False
        last_error = ""
        for execute, arguments in (
            ("eject", {"id": "cd0"}),
            ("eject", {"device": "cd0"}),
            ("device_del", {"id": "cd0"}),
        ):
            try:
                client.command(execute, arguments)
                removed = True
                break
            except SystemExit as exc:
                last_error = str(exc)
        if not removed:
            raise SystemExit(f"could not remove the installer USB\n{last_error}")
        client.command("system_reset")
        capture_menu(
            client,
            serial,
            args.work,
            args.shots,
            f"{args.name}-boot-menu",
            "*SurfOS",
            "Fedora Linux",
            90,
        )
        deadline = time.time() + args.install_seconds
        while time.time() < deadline:
            text = serial.read_bytes()
            install_at = text.rfind(b"SURFOS-INSTALL-OK")
            chunk = text[install_at:] if install_at >= 0 else b""
            if b"SURFOS-BOOT-FAIL" in chunk or b"SURFOS-BOOTC-REF-MISSING" in chunk:
                print_boot_checks(chunk)
                tail = chunk[-4000:].decode("utf-8", "replace")
                raise SystemExit(f"installed system failed the first-boot check\n{tail}")
            logged_in = b"surfos login:" in chunk
            if b"SURFOS-BOOT-OK" in chunk and logged_in:
                time.sleep(12)
                shot(client, args.work, args.shots, f"{args.name}-first-boot")
                print_boot_checks(serial.read_bytes()[install_at:])
                require_boot_checks(serial.read_bytes()[install_at:])
                return
            time.sleep(5)
        tail = serial.read_bytes()[-4000:].decode("utf-8", "replace")
        raise SystemExit(f"installed system did not boot\n{tail}")
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=20)
            except subprocess.TimeoutExpired:
                proc.kill()


if __name__ == "__main__":
    main()
