# Threat model

SurfOS is a single-user desktop on an immutable image. The person at the
keyboard can read their own files. They cannot turn the protections below
off, and a program running as that person cannot either.

## Assets

- The boot chain, kernel, and read-only system image.
- Disk encryption keys and the sign-in passphrase.
- The user's documents.
- The update signing key, which is not on the device.
- The event log of blocked actions.

## Adversaries

- A remote attacker on the network.
- A downloaded file or a compromised sandboxed application.
- A local user trying to disable enforcement, the firewall, or updates.
- Someone who steals a powered-off computer.
- Someone with brief physical access to the firmware setup.

Out of scope: a person who already unlocked a logged-in session, a flaw in
the processor's boot ROM, and legal compulsion of the image signing key.

## Controls

| Threat | Control |
| --- | --- |
| Tampered system files | Read-only composefs/ostree root. `/usr` is replaced only by an image update. |
| Bad update | Tide verifies an ed25519 signature, checks the image name is `ghcr.io/spacemoney-io/surfos`, and refuses a staged digest that does not match the manifest. Container policy also requires a cosign signature from the release public key. Greenboot rolls back if SELinux, the firewall, or the image root is missing. |
| Bootkit | UEFI Secure Boot verifies a signed UKI. The kernel command line is inside that UKI in a sealed build, so a boot-menu edit cannot set permissive mode. |
| Stolen disk | LUKS2. The installer asks for a passphrase. Enrollment with the TPM plus that PIN is the production default (`systemd-cryptenroll --tpm2-device=auto --tpm2-with-pin=yes`). The TPM alone is not enough. |
| Stolen running laptop | Measured boot records the UKI. Full memory attacks and an unlocked session are residual risks. |
| Policy bypass by the user | No root login, no `sudo`, polkit `NO` for package kits, Flatpak changes, and superuser execution. Helm has no security toggles. |
| Sandbox escape via a store app | Flatpak plus a catalog that cannot grant `host` or `home`. Harbor's install plan strips those permissions. |
| Drive-by network service | nftables policy drop on input and forward. Secure shell is disabled. |
| Kernel and userspace poking | Lockdown, signed modules, hardened sysctl, ptrace restricted to an administrator (and there is no administrator shell), USBGuard default block except hubs and human-interface devices. |
| Malicious download | Breakwater watches Downloads, honors clamd results, and quarantines a malicious verdict. Finished downloads are marked untrusted even when the scan is clean. The classic antivirus test string is caught even when the daemon is down. |
| Phone-home | No product telemetry. Package metadata counters are off. The browser policy locks telemetry off. Crash dumps are discarded. |
| Hidden log wipe | The event log has no clear operation. |

## Locked checks

Breakwater marks the system unhealthy when any of these are missing, and
none of them have an off switch:

- read-only image root
- SELinux enforcing
- Secure Boot
- measured boot
- disk encryption
- inbound default-deny
- USBGuard
- signed automatic updates
- telemetry left disabled
- root login locked
- kernel lockdown
- scanner present

A developer image does not flip any of these to passing.

## Residual risk

`/etc` and `/var` are writable by root. There is no root login, but a
sandbox escape that reaches the host as root could change local policy
until the next image boot replaces `/usr`. The signed UKI and read-only
image limit what survives a reboot. Flatpak is not a perfect sandbox.
User namespaces stay enabled because the sandboxes need them. Hyper-threading
is disabled with `nosmt`, which does not close every speculative-execution
bug. USB devices present before USBGuard starts are a gap during early boot.
Firmware and the distribution's third-party boot shim, when used, are
trusted to the extent the owner enrolled those keys. Owner-keyed Secure
Boot, enrolled in firmware setup, is the stronger default and is what the
seal script expects.

A management engine inside the processor is below the operating system.
Breakwater can report it, isolate devices, and record connection attempts
that reach the host. It cannot guarantee detection or removal of a
hardware-level implant, and it does not write firmware on a board that is
not on its list. The report page states that limit in the text the user
sees. See docs/FIRMWARE.md.

Parchment annotates PDFs. It is not a full page-layout rewriter.

SurfOS Browser confines the engine to its profile and to Downloads, locks
the content sandbox at its maximum level, and deletes a disposable profile
when that window closes. If the independent build is not installed, the
same launcher runs the distribution ESR package and labels the window as
fallback mode. No browser is perfectly safe. A page can still attack the
engine, and a sandbox escape can reach the user. Safe Browsing stays on
and contacts its provider. DNS over HTTPS defaults to Quad9 and can be
changed. Details and the trademark boundary are in docs/BROWSER.md.

## Local agent

The pinned AI-Bot build listens on loopback. Enrollment is one owner, stored
in that person's home. A second home cannot enroll, and a fleet clone cannot
enroll one either. Clone records must name a loopback listen host. Inter-bot
traffic is loopback. Owner-enabled connectors may open outbound HTTPS; the
host firewall still drops new inbound packets, and the dashboard is not
bound to a public address. Model downloads require an explicit confirmation,
a published checksum, and a scan. The permission mode stays on confirmation
even when the selected weights do not refuse a prompt. The agent is replaced
only by a signed image update.

## Reporting

Report vulnerabilities privately to the repository maintainers. Do not
include exploit code in a public issue. This tree has no production signing
key to rotate; operators rotate the key they injected at image build time.
