# Make a SurfOS USB

Use this when the computer is new, the drives are empty, and there is no
operating system to start from. The installer is a hybrid ISO. It boots
with UEFI whether Secure Boot is on or off, because it uses the
distribution's signed shim and kernel. A legacy BIOS/CSM boot entry is
included when the image builder writes one. If that entry does not appear,
leave CSM off and boot the UEFI entry.

Check the published SHA-256 before you write the stick. The signature file
next to the ISO is checked with the public key from the release. Do not
use a key that arrived only inside the ISO.

The installer starts on its own. It lists each internal disk with its model
and size, including blank NVMe and SATA drives. Removable disks are not
offered, so the stick you booted from is not the target. Nothing is erased
until you type `ERASE`. The disk is then LUKS2. The account passphrase is
the same passphrase. Secure Boot stays on; the installed system keeps the
signed bootloader. Replacing those keys is a later Breakwater step, and
doing it before an owner-signed bootloader exists can stop the machine
from starting.

No network is required. If a cable or a wireless link is already up, the
first boot notes that Tide can look for a signed update. The install itself
does not download one.

## Linux

```sh
lsblk
sudo dd if=surfos.iso of=/dev/sdX bs=4M conv=fsync status=progress
sync
```

`sdX` is the whole stick, not a partition and not the disk you are using
now. `dd` is enough. Fedora Media Writer and balenaEtcher write the same
hybrid image.

## macOS

```sh
diskutil list
diskutil unmountDisk /dev/diskN
sudo dd if=surfos.iso of=/dev/rdiskN bs=4m
sync
```

Use the raw disk (`rdiskN`), the whole stick.

## Windows

Rufus must be in DD mode. ISO mode rewrites the stick and can drop the UEFI
boot image. balenaEtcher and Fedora Media Writer write the file as it is.
Ventoy can keep the ISO as a file on its data partition; choose that file
from the Ventoy menu. A stick made with `dd` does not need Ventoy.

## Firmware boot menu

Open the one-time boot menu before the current disk starts:

| Firmware | Key |
| --- | --- |
| Many desktops | F12 |
| MSI | F11 |
| ASUS | F8 or Esc |
| Dell | F12 |
| HP | F9 or Esc |
| Lenovo | F12 or Fn+F12 |
| Acer | F12 |
| Framework | F12 |
| Gigabyte | F12 |
| Setup, when the menu is hidden | Del or F2 |

Turn Fast Boot off while you are installing. Fast Boot skips USB, so the
stick never appears. Prefer the UEFI entry named for the stick or for
UEFI. If CSM or legacy boot is enabled, the firmware may hide that entry
or start an empty legacy device instead. Disable CSM unless you are
deliberately using the legacy entry. Secure Boot can stay on.

After `ERASE`, the machine restarts into the new system. The first boot
runs the Breakwater hardware and firmware report. Read the limits at the
top of that report.
