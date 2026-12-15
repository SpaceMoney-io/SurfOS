# Developer re-provisioning

SurfOS has no switch that turns the locked protections off. Helm rejects
every `security.*` setting. Polkit denies package installation, sandbox
overrides, and superuser command execution. The root account has no login.

A developer image is a different image. It is produced only by rebuilding
and reinstalling, which replaces the encrypted disk.

## Build

```sh
export SURFOS_DEVELOPER=1
export SURFOS_INSTALL_PASSPHRASE='choose a long passphrase'
scripts/build-image.sh
```

The build argument writes `/usr/lib/surfos/developer-mode` into the
immutable image. A production image does not contain that file, and a
running system cannot create it.

## Install

Boot the new image from installation media or from the lab disk. The
installer formats the encrypted volumes. There is no path that converts a
booted production system into a developer system.

## What the developer image adds

`surfos-tide overlay` runs `bootc usroverlay` with no extra arguments, and
only when the marker file is present. The image also keeps a compiler and
a container tool so the unofficial application rebuilds can be produced.

## What it does not add

SELinux stays enforcing. The inbound firewall stays default-deny. Secure
boot, measured boot, disk encryption, the scanner, and the ban on root
login stay in force. Breakwater still reports a failed posture if any of
those checks fail. The marker is reported as information, not as a waiver.
