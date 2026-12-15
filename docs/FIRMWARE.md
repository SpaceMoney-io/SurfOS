# Firmware, containment, and the decoy

Breakwater's first-boot page is a report of what this computer showed the
operating system. Read these limits before the details:

- The hardware check detects, updates, and can re-flash known firmware
  issues and misconfigurations. It cannot guarantee detection or removal of
  hardware-level implants.
- A backdoor running inside the CPU management engine operates below the
  operating system and cannot be sandboxed by software. SurfOS isolates
  devices, cuts the management engine network path where that is possible,
  and traps remote attempts.
- CPU microcode, and a management engine on a board that is not on the
  known-safe list, cannot be fully removed by software.
- Nothing on the report means every backdoor is gone. Lines say verified,
  offered, replaced, disabled, or unverifiable. A first boot has not
  written firmware, so "replaced" is empty until a later write actually
  finishes.

## What a first boot does

It reads SMART health, offers a memory test (it does not start one), reads
temperatures and battery capacity, and keeps a short list of kernel
hardware-error lines. It reads Secure Boot and whether a TPM device exists.
It reads an fwupd Host Security Id report when `fwupdmgr` is installed,
including SPI write-protect when fwupd publishes that attribute. It does
not run CHIPSEC. If you paste a CHIPSEC log later, unread checks stay
"not run", not "passed".

Intel ME and AMD PSP are reported when the PCI bus shows them. Seeing the
device is not proof of a backdoor. Not seeing it is not proof it is gone.

## Firmware writes

A write requires all of the following. Missing any one of them is a refusal:

- the board is on the curated list in `firmware.rs`
- the phrase `REFLASH`
- a firmware backup of at least 1 MiB
- AC power
- a battery above 50% when a battery is present, or no battery on a desktop
- an unreadable battery is treated as "do not write"

Unknown boards get a read-only report and no write. That includes
vendor-signed fwupd updates, open-firmware replacement, the HAP bit, and
Secure Boot key replacement.

The list is short on purpose. It names boards publicly documented by
Dasharo, coreboot, Libreboot, or the me_cleaner manual's tested range
(through ME 11, on specific ThinkPad models). A missing board is a refusal,
not a guess. Newer Intel management engines are reported and left alone.
`me_cleaner --soft-disable-only` sets the HAP or AltMeDisable bit. SurfOS
does not automatically delete ME modules. The tool is not vendored; the
plan names it and refuses to pretend it ran when it is not installed.

Open firmware (coreboot, Dasharo, Libreboot) is offered with the upstream
URL. SurfOS does not ship a firmware image and will not flash one until a
reproducible digest is pinned for that board. No digest is pinned in this
repository, so the offer does not become a write.

Vendor fwupd updates are `fwupdmgr update <device-id>` with no switch that
disables signature checks. The device id has to come from fwupd.

## Owner Secure Boot keys

On a listed board, after `REFLASH` and the other gates, the plan enrolls
keys you supply and deletes KEK and db entries whose owner name contains
Microsoft. SurfOS keys are not in git. If a discrete NVIDIA or AMD display
is present, the plan stops until you acknowledge that those option ROMs may
go blank or fail before the operating system loads. The acknowledgement is
a warning, not a promise that video will work.

SPI write-protect is reported from fwupd when the attribute exists. SurfOS
does not flip an unknown control register on an unlisted board.

TPM PCR 0, 2, 4, and 7 can be saved and compared later. A change raises an
alert that the firmware measurement moved. A match means "same as the
baseline taken on this computer", not "the firmware is clean".

## Devices

The image kernel command line asks for strict IOMMU isolation
(`intel_iommu=on`, `amd_iommu=force_isolation`, `iommu.strict=1`,
`iommu=force`, early PCI DMA disabled). USBGuard still blocks new USB
devices until you allow one. Bolt is installed with `AuthMode = disabled`,
so Thunderbolt and USB4 devices are not authorized by themselves. The
report lists IOMMU groups and USB devices that are still waiting.

## Management-engine network

Intel AMT, vPro, and ISM, and AMD DASH, are detected from PCI names when
the operating system can see them. Traffic from a management engine can
leave through the onboard NIC (commonly an Intel I217, I218, or I219)
without the operating system seeing it. The practical cut is:

1. Unprovision AMT. The plan's command is `meshcmd AmtUnprovision`, and it
   runs only after you type `DISABLE`.
2. Use a USB or PCIe network adapter the management engine does not share.
3. Then disable the onboard port.

If that onboard port is the only network port, SurfOS refuses to turn it
off. Disabling it would take the computer off the network, and it would not
remove the management engine.

## Decoy

When the management engine is disabled or simply not what the operating
system can see, a sandboxed service listens on TCP 16992–16995, 623, 664,
and 5900, and on UDP 623. It reads at most 2 KiB, hashes those bytes, waits,
and answers with a fixed banner. The banner does not contain the bytes it
received. The payload is not stored, not executed, and not sent anywhere
except back down the same accepted socket as that fixed banner. The service
does not open connections of its own. That is not "hacking back".

Each attempt is appended to a hash-chained log: time, source address, port,
protocol, and payload hash, plus the hash of the previous record. The
Breakwater report shows those lines. The decoy is on unless
`/var/lib/surfos/decoy-disabled` exists (`surfos-breakwater decoy-off` and
`decoy-on`). The host filter allows those ports so the decoy can see
attempts. Turning the decoy off stops the process; the filter rules stay
until the image changes, and a closed port is not a tarpit.

A private network namespace would hide the decoy, so the unit keeps the
host network and drops the other privileges: no home directory, no
devices, no new privileges, and only the capability needed to bind those
ports.

The decoy only sees packets that reach the operating system. A management
engine that bypasses the operating system on its own NIC is outside it.
