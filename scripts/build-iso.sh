#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a hybrid SurfOS installer ISO from the bootc image.
# SURFOS_CI_INSTALL=1 selects the CI-only unattended kickstart. Release
# builds leave that variable unset.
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
generated="$root/out/installer.ks"
config="$root/out/iso-config.toml"
python3 - "$root" "$generated" "$config" "$ci" <<'PY'
import pathlib
import sys

root, generated, config, ci = sys.argv[1:]
script = pathlib.Path(root, "os/usr/libexec/surfos-live-confirm").read_text(encoding="utf-8")
if "SURFOS_SCRIPT" in script or "'''" in script:
    raise SystemExit("confirmation program collides with its wrapper")
mode = "/tmp/surfos-live-confirm --unattended" if ci == "1" else "/tmp/surfos-live-confirm"
if ci == "1":
    post = """
%post --nochroot --erroronfail
#!/bin/bash
printf 'SURFOS-INSTALL-OK\\n' > /dev/ttyS0 || true
%end
%post
#!/bin/bash
mkdir -p /var/lib/surfos
if ip route show default >/dev/null 2>&1; then
    printf '1\\n' > /var/lib/surfos/updates-offered || true
fi
exit 0
%end
"""
else:
    post = """
%post
#!/bin/bash
mkdir -p /var/lib/surfos
if ip route show default >/dev/null 2>&1; then
    printf '1\\n' > /var/lib/surfos/updates-offered || true
fi
exit 0
%end
"""
text = f"""text
lang en_US.UTF-8
keyboard us
timezone UTC --utc
rootpw --lock
selinux --enforcing
reboot
%pre --erroronfail
#!/bin/bash
cat > /tmp/surfos-live-confirm <<'SURFOS_SCRIPT'
{script}SURFOS_SCRIPT
chmod 0755 /tmp/surfos-live-confirm
modprobe qemu_fw_cfg >/dev/null 2>&1 || true
{mode}
%end
%include /tmp/surfos-confirmed.ks
{post}
"""
path = pathlib.Path(generated)
path.write_text(text, encoding="utf-8")
path.chmod(0o644)
toml = (
    "[customizations.kernel]\n"
    'append = "systemd.gpt_auto=0 console=tty0 console=ttyS0,115200"\n\n'
    "[customizations.installer.kickstart]\n"
    "contents = '''\n"
    + text
    + "'''\n"
)
pathlib.Path(config).write_text(toml, encoding="utf-8")
PY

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

"${podman[@]}" run --rm --privileged \
    --security-opt label=disable \
    --security-opt apparmor=unconfined \
    --security-opt seccomp=unconfined \
    --pids-limit=-1 \
    -v /dev:/dev \
    -v "$root/out:/output" \
    -v "$config:/config.toml:ro" \
    -v /var/lib/containers/storage:/var/lib/containers/storage \
    quay.io/centos-bootc/bootc-image-builder:latest \
    --type anaconda-iso \
    --rootfs ext4 \
    --chown "$(id -u):$(id -g)" \
    --config /config.toml \
    --force-repo https://archives.fedoraproject.org/pub/archive/fedora/linux/releases/42/Everything/x86_64/os/ \
    --force-repo https://archives.fedoraproject.org/pub/archive/fedora/linux/updates/42/Everything/x86_64/ \
    localhost/surfos:latest

iso="$(find "$root/out" -name '*.iso' -print -quit || true)"
if [[ -z "$iso" ]]; then
    echo "bootc-image-builder did not write an ISO." >&2
    exit 1
fi
echo "iso: $iso"
