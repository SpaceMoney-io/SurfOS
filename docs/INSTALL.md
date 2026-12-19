# Install SurfOS

A new PC with empty drives uses the USB installer in [USB.md](USB.md).
The steps below are for a computer that still starts another system.

SurfOS replaces the operating system on the whole internal drive. The
Windows program that starts this is **SurfOS Installer**. It does not erase
anything until you type `ERASE`. A dry-run prints the plan and writes
nothing. Cancel leaves the computer as it is.

## What you need

- A 64-bit PC with UEFI. A 32-bit PC or a legacy-only BIOS will be refused.
- At least 4 GiB of memory and an internal disk of at least 40 GiB.
- The SurfOS image, its published SHA-256, and its signature. The installer
  refuses the file if either check fails. The container image is
  `ghcr.io/spacemoney-io/surfos`, published by this repository. An update
  from any other registry is refused, and an unsigned copy of this image
  is refused.
- Optional: a removable drive if you want a copy of Documents, Pictures, and
  Desktop first. You can skip the copy.
- Secure Boot may be on or off. The report shows which. Owner keys are
  enrolled later; the installer does not turn Secure Boot off to get past
  the check.

## What the installer does, in order

1. It checks the firmware, the processor width, memory, disk size, and the
   Secure Boot state.
2. It downloads the image over HTTPS and checks the signature and the
   SHA-256. A mismatch stops the install.
3. It offers to copy Documents, Pictures, and Desktop to a removable drive.
   Skip is a finished choice. There is no default that copies or deletes.
4. If BitLocker protection is on, it tells you how to read the recovery key
   and how to suspend protection for one restart:
   - `manage-bde -protectors -get C:`
   - the device recovery page on the account that encrypted the drive
   - `manage-bde -protectors -disable C: -RebootCount 1`
   Suspending protection does not erase the drive. Keep the recovery key
   until SurfOS is installed, in case you turn back.
5. It shows one warning: the entire selected drive will be erased, including
   Windows, recovery tools, and boot entries. The confirm button stays off
   until the box contains `ERASE` and the earlier steps are done. Cancel is
   always available before that.
6. Only then does it stage a boot entry, or write a removable disk if you
   chose that path. After you reboot, the installer environment wipes the
   named disks, creates a LUKS2 volume, installs SurfOS, enrolls Secure
   Boot, and removes leftover Windows boot entries.

A confirmation token is bound to the disk serials from the machine you
confirmed. If those serials do not match the machine that boots the
installer, it stops and asks you to type `ERASE` again. It also refuses to
wipe the disk that still holds the running system. The installer environment
is meant to run from a RAM root or from a different disk.

Dry-run is the command-line default. Execute mode still requires the phrase.
The writers themselves also refuse to run unless `SURFOS_INSTALL_EXECUTE=1`
is set, which the installer window sets only after `ERASE`.

## After the first boot

Breakwater writes a hardware and firmware report. Read the paragraphs at
the top before you trust any green line. The details are in
[FIRMWARE.md](FIRMWARE.md).

## Windows programs on SurfOS

Flagon is the preinstalled runner. It is Bottles, with Wine and Proton,
inside a Flatpak sandbox. Double-click an `.exe` or `.msi` to open it.
Flagon runs most Windows applications. Some programs that depend on kernel
anti-cheat or special drivers will not work. The sandbox does not see the
host filesystem or the whole home directory.

## If you stop

Close the window, or press Cancel, before you type `ERASE`. Nothing has
been staged and the drive is unchanged. After you type `ERASE` and leave
dry-run, the next boot is the erase.
