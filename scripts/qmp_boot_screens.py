#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Boot a SurfOS qcow2 and save QMP screendumps of the CI tour."""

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

SHOTS = [
    "desktop-crest",
    "desktop-lumen",
    "desktop-nightwave",
    "desktop-drift",
    "desktop-keel",
    "cove-aibot-shortcuts",
    "wardrobe",
    "helm",
    "harbor",
    "breakwater-firmware",
    "tide",
    "browser-status",
    "browser-window",
    "aibot-chat",
    "aibot-team",
    "aibot-connections",
    "aibot-security",
    "aibot-inspector",
]
KEYS = {"meta_l", "esc", "ret", "spc"}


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


def qmp_connect(path: Path, deadline: float) -> Qmp:
    while time.time() < deadline:
        try:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.connect(str(path))
            sock.settimeout(30)
            client = Qmp(sock)
            client.read()
            client.command("qmp_capabilities")
            return client
        except (FileNotFoundError, ConnectionRefusedError, OSError):
            time.sleep(0.2)
    raise SystemExit("QMP socket did not come up")


def send_key(client: Qmp, qcode: str) -> None:
    client.command("send-key", {"keys": [{"type": "qcode", "data": qcode}]})


def send_text(client: Qmp, text: str) -> None:
    for char in text:
        if char not in "0123456789abcdef":
            raise SystemExit("refusing to type an unexpected passphrase character")
        send_key(client, char)
        time.sleep(0.03)
    send_key(client, "ret")


def screendump(client: Qmp, ppm: Path) -> None:
    ppm.unlink(missing_ok=True)
    client.command("screendump", {"filename": str(ppm)})


def ppm_to_png(ppm: Path, png: Path) -> tuple[int, int, float]:
    data = ppm.read_bytes()
    if not data.startswith(b"P6"):
        raise SystemExit(f"{ppm} is not a binary PPM")
    header, _, rest = data.partition(b"\n")
    parts: list[bytes] = []
    body = rest
    while len(parts) < 3:
        line, _, body = body.partition(b"\n")
        if line.startswith(b"#") or not line:
            continue
        parts.extend(line.split())
    width = int(parts[0])
    height = int(parts[1])
    depth = int(parts[2])
    if depth != 255:
        raise SystemExit(f"unsupported PPM depth {depth}")
    need = width * height * 3
    if len(body) < need:
        raise SystemExit(f"PPM truncated: {len(body)} < {need}")
    pixels = body[:need]
    colors: set[bytes] = set()
    step = max(1, (width * height) // 4000)
    for index in range(0, width * height, step):
        offset = index * 3
        colors.add(pixels[offset : offset + 3])
    darkness = 0.0 if len(colors) > 1 else 1.0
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
    return width, height, darkness


def find_firmware() -> tuple[Path, Path]:
    candidates = [
        (
            Path("/usr/share/OVMF/OVMF_CODE_4M.fd"),
            Path("/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ),
        (Path("/usr/share/OVMF/OVMF_CODE.fd"), Path("/usr/share/OVMF/OVMF_VARS.fd")),
        (Path("/usr/share/ovmf/OVMF.fd"), Path("/usr/share/ovmf/OVMF_VARS.fd")),
    ]
    for code, vars_ in candidates:
        if code.is_file() and vars_.is_file():
            return code, vars_
    raise SystemExit("OVMF firmware was not found")


def find_qcow(root: Path) -> Path:
    found = sorted(root.glob("out/**/*.qcow2"))
    if not found:
        raise SystemExit("no qcow2 under out/")
    return found[0]


def qemu_command(accel: str, qcow: Path, work: Path) -> list[str]:
    code, vars_src = find_firmware()
    vars_dst = work / "ovmf_vars.fd"
    shutil.copyfile(vars_src, vars_dst)
    if accel == "kvm":
        machine = ["-machine", "q35,accel=kvm", "-cpu", "host"]
    else:
        machine = ["-machine", "q35,accel=tcg", "-cpu", "max"]
    return [
        "qemu-system-x86_64",
        "-name",
        "surfos",
        *machine,
        "-m",
        "6144",
        "-smp",
        "2",
        "-no-reboot",
        "-display",
        "none",
        "-vga",
        "std",
        "-qmp",
        f"unix:{work / 'qmp.sock'},server=on,wait=off",
        "-serial",
        f"file:{work / 'logs' / 'serial.log'}",
        "-virtfs",
        f"local,path={work / 'share'},mount_tag=ci,security_model=mapped,id=ci0",
        "-drive",
        f"if=pflash,format=raw,readonly=on,file={code}",
        "-drive",
        f"if=pflash,format=raw,file={vars_dst}",
        "-drive",
        f"file={qcow},if=virtio,format=qcow2",
        "-netdev",
        "user,id=n0",
        "-device",
        "virtio-net-pci,netdev=n0",
    ]


def start_qemu(command: list[str], log_path: Path) -> subprocess.Popen:
    log = log_path.open("ab")
    return subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)


def png_rgb(data: bytes) -> tuple[int, int, bytes]:
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise SystemExit("screenshot is not a png")
    pos = 8
    width = height = color = 0
    interlace = 1
    idat = b""
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        tag = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        if tag == b"IHDR":
            width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            if depth != 8 or interlace != 0 or color not in (2, 6):
                raise SystemExit(f"unsupported png depth={depth} color={color}")
        elif tag == b"IDAT":
            idat += chunk
        elif tag == b"IEND":
            break
        pos += 12 + length
    raw = zlib.decompress(idat)
    channels = 3 if color == 2 else 4
    stride = width * channels

    def paeth(left: int, up: int, upper_left: int) -> int:
        estimate = left + up - upper_left
        if abs(estimate - left) <= abs(estimate - up) and abs(estimate - left) <= abs(estimate - upper_left):
            return left
        if abs(estimate - up) <= abs(estimate - upper_left):
            return up
        return upper_left

    out = bytearray(width * height * 3)
    prev = bytearray(stride)
    index = 0
    for y in range(height):
        filt = raw[index]
        index += 1
        row = bytearray(raw[index : index + stride])
        index += stride
        for x in range(stride):
            left = row[x - channels] if x >= channels else 0
            up = prev[x]
            upper_left = prev[x - channels] if x >= channels else 0
            value = row[x]
            if filt == 1:
                value = (value + left) & 255
            elif filt == 2:
                value = (value + up) & 255
            elif filt == 3:
                value = (value + ((left + up) // 2)) & 255
            elif filt == 4:
                value = (value + paeth(left, up, upper_left)) & 255
            row[x] = value
        prev = row
        for x in range(width):
            start = (y * width + x) * 3
            src = x * channels
            out[start : start + 3] = row[src : src + 3]
    return width, height, bytes(out)


def average_hash(pixels: bytes, width: int, height: int, cells: int = 32) -> int:
    values: list[float] = []
    for y in range(cells):
        y0 = y * height // cells
        y1 = max(y0 + 1, (y + 1) * height // cells)
        ystep = max(1, (y1 - y0) // 4)
        for x in range(cells):
            x0 = x * width // cells
            x1 = max(x0 + 1, (x + 1) * width // cells)
            xstep = max(1, (x1 - x0) // 4)
            total = 0
            count = 0
            for sy in range(y0, y1, ystep):
                for sx in range(x0, x1, xstep):
                    offset = (sy * width + sx) * 3
                    total += pixels[offset] + pixels[offset + 1] + pixels[offset + 2]
                    count += 1
            values.append(total / max(1, count))
    mean = sum(values) / len(values)
    bits = 0
    for index, value in enumerate(values):
        if value >= mean:
            bits |= 1 << index
    return bits


def black_ratio(pixels: bytes) -> float:
    dark = 0
    samples = 0
    step = max(3, (len(pixels) // 3 // 8000) * 3)
    for offset in range(0, len(pixels) - 2, step):
        samples += 1
        if pixels[offset] + pixels[offset + 1] + pixels[offset + 2] < 36:
            dark += 1
    return dark / max(1, samples)


def hamming(left: int, right: int) -> int:
    return (left ^ right).bit_count()


def capture(ppm: Path, png: Path, client: Qmp) -> None:
    screendump(client, ppm)
    width, height, darkness = ppm_to_png(ppm, png)
    print(f"captured {png.name} {width}x{height} blank={darkness:.0f}", flush=True)
    if width < 320 or height < 200 or darkness == 1.0:
        raise SystemExit(f"{png.name} looks blank ({width}x{height})")


def main() -> None:
    root = Path(os.environ.get("SURFOS_ROOT", ".")).resolve()
    work = Path(os.environ.get("SURFOS_SCREEN_DIR", root / "screens")).resolve()
    share = work / "share"
    shots = work / "png"
    logs = work / "logs"
    for directory in (share, shots, logs):
        directory.mkdir(parents=True, exist_ok=True)
    qcow = find_qcow(root)
    passphrase = os.environ.get("SURFOS_INSTALL_PASSPHRASE", "")
    accel = os.environ.get("SURFOS_ACCEL", "kvm")
    command = qemu_command(accel, qcow, work)
    print(f"booting {qcow} with {accel}", flush=True)
    proc = start_qemu(command, logs / "qemu.log")
    time.sleep(3)
    if proc.poll() is not None and accel == "kvm":
        print("kvm did not start; retrying with tcg", flush=True)
        command = qemu_command("tcg", qcow, work)
        proc = start_qemu(command, logs / "qemu.log")
        time.sleep(3)
    if proc.poll() is not None:
        raise SystemExit(f"qemu exited {proc.returncode}; see {logs / 'qemu.log'}")

    client = qmp_connect(work / "qmp.sock", time.time() + 60)
    typed = False
    pending: set[str] = set(SHOTS)
    seen: set[str] = set()
    previous_hash: int | None = None
    earlier: list[tuple[str, int]] = []
    deadline = time.time() + 50 * 60
    serial_pos = 0
    try:
        while pending and time.time() < deadline:
            if proc.poll() is not None:
                raise SystemExit(f"qemu exited early ({proc.returncode})")
            if (share / "failed").is_file():
                raise SystemExit(f"guest tour failed: {(share / 'failed').read_text()}")
            need = share / "needkey"
            if need.is_file():
                key = need.read_text(encoding="utf-8").strip()
                if key in KEYS:
                    send_key(client, key)
                    (share / "keysent").write_text("1\n", encoding="utf-8")
                need.unlink(missing_ok=True)
            serial = work / "logs" / "serial.log"
            if serial.is_file():
                text = serial.read_bytes()
                chunk = text[serial_pos:].decode("utf-8", "replace")
                serial_pos = len(text)
                lowered = chunk.lower()
                if (
                    not typed
                    and passphrase
                    and ("passphrase" in lowered or "luks" in lowered)
                    and len(pending) == len(SHOTS)
                ):
                    send_text(client, passphrase)
                    typed = True
                for line in chunk.splitlines():
                    if line.startswith("READY "):
                        seen.add(line.split(maxsplit=1)[1].strip())
                    elif line.startswith("NEEDKEY "):
                        key = line.split(maxsplit=1)[1].strip()
                        if key in KEYS:
                            send_key(client, key)
                            (share / "keysent").write_text("1\n", encoding="utf-8")
            for name in list(pending):
                if not (share / f"ready-{name}").is_file() and name not in seen:
                    continue
                time.sleep(1.5)
                ppm = logs / f"{name}.ppm"
                png = shots / f"{name}.png"
                guest_png = share / f"{name}.png"
                last_error = "blank"
                for _ in range(4):
                    try:
                        capture(ppm, png, client)
                        last_error = ""
                        break
                    except SystemExit as exc:
                        last_error = str(exc)
                        time.sleep(3)
                if last_error and guest_png.is_file() and guest_png.stat().st_size > 8000:
                    png.write_bytes(guest_png.read_bytes())
                    print(f"captured {png.name} from the guest", flush=True)
                    last_error = ""
                if last_error:
                    raise SystemExit(last_error)
                width, height, pixels = png_rgb(png.read_bytes())
                if black_ratio(pixels) > 0.90:
                    raise SystemExit(f"{png.name} is still the splash or a blank screen")
                digest = average_hash(pixels, width, height)
                if previous_hash is not None:
                    distance = hamming(previous_hash, digest)
                    print(f"hash distance {png.name} {distance}", flush=True)
                    if distance < 24:
                        raise SystemExit(
                            f"{png.name} looks like the previous screenshot (distance {distance})"
                        )
                for older_name, older_hash in earlier:
                    distance = hamming(older_hash, digest)
                    if distance < 8:
                        raise SystemExit(
                            f"{png.name} matches {older_name} (distance {distance})"
                        )
                earlier.append((name, digest))
                previous_hash = digest
                (share / f"acked-{name}").write_text("1\n", encoding="utf-8")
                pending.remove(name)
                seen.discard(name)
            time.sleep(0.4)
        if pending:
            raise SystemExit("missing screenshots: " + ", ".join(sorted(pending)))
    finally:
        try:
            client.command("quit")
        except (OSError, SystemExit):
            proc.terminate()
        try:
            proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
    print("all screenshots captured", flush=True)


if __name__ == "__main__":
    main()
