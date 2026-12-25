# SurfOS Browser

SurfOS Browser is an independent build of the Gecko engine from Firefox ESR.
It is not Firefox. It does not use the Firefox name, logos, or visual
identity as its own. The Firefox name appears only where this tree has to
identify the upstream project, which is the nominative use Mozilla's
trademark policy allows.

The Mozilla Public License 2.0 covers the engine and these modifications.
The source changes are this directory: the branding overlay, the builtin
extension, the patch queue, the policies, and `mozconfig`. The upstream
tarball is not vendored. `ESR.lock` records the exact URL and SHA-256.
Combine that tarball with this overlay to rebuild the corresponding source.

## What is pinned

`ESR.lock` names Firefox ESR `153.9.0esr` and a signed uBlock Origin package.
Security updates are not applied by the browser's own updater. That updater
is compiled out. Tide replaces the whole signed image, including this pin.
A newer ESR does not reach a running system until the pin moves and a new
image is signed.

`scripts/check-esr-update.sh` compares the pin with Mozilla's current ESR
version. Pull requests run it, and `.github/workflows/esr-watch.yml` runs it
every day on the default branch. A mismatch fails the job. That is the flag
to rebase `browser/patches` and ship a new image. It does not download or
install anything by itself.

## Build

```sh
scripts/build-browser.sh
```

That verifies the tarball, copies `browser/overlay` onto the tree, and applies
`browser/patches/series` with no fuzz. It does not compile.

```sh
SURFOS_BROWSER_COMPILE=1 scripts/build-browser.sh
```

That runs `./mach build` with `browser/mozconfig`. A full Gecko compile needs
a large disk, a lot of memory, and a toolchain (`clang`, `rustc`, `cbindgen`,
`node`, `m4`, `python3`, and the usual GTK build dependencies). It does not
fit the default pull-request runner, so the overlay check stops after the
patches apply.

```sh
scripts/compile-browser-stage.sh
```

That downloads the official Mozilla Firefox ESR Linux x86_64 tarball named
in `ESR.lock`, checks the SHA-256 against the pin and Mozilla's published
`SHA256SUMS`, overlays SurfOS branding into `browser/omni.ja`, installs the
locked policies and autoconfig, and writes a signed engine tarball.
`.github/workflows/browser-build.yml` runs that packager. The official
package already contains signed `libxul` and RLBox, compiled into `libxul`
as wasm2c. The image copies the tarball to
`/usr/lib/surfos/browser/lib/surfos-browser` when the artifact is present.

The build turns off telemetry reporting, the crash reporter, the health
report, Normandy studies, and the updater. Pocket, sponsored stories, and
sponsored suggestions are disabled in the branding preferences that the build
compiles in, and locked again by policy. The new-tab implementation remains
in the upstream tree because deleting it does not rebase cleanly; those feeds
are not allowed to run.

The application id stays the upstream id so a signed content blocker still
installs. The visible name, vendor, and icons are SurfOS. Unsigned add-ons
are allowed only in the app and system scopes, which is how this builtin
extension is packaged. `xpinstall.signatures.required` stays on for add-ons
the user installs.

## Protections

Policies in `policies.json` are locked except where a control is meant to
stay changeable:

- HTTPS-Only mode is forced on.
- DNS over HTTPS defaults to Quad9 (`https://dns.quad9.net/dns-query`) and is
  not locked, so the resolver can be changed. Fallback to the system resolver
  stays on so a failed resolver does not take the network down.
- Telemetry, studies, Pocket, and sponsored content are off.
- Strict tracking protection and fingerprinting protection are locked on.
  `privacy.resistFingerprinting` is left unlocked and off. Turning it on
  spoofs the timezone, screen, and canvas in ways that break ordinary sites.
  Fingerprinting protection is the setting that stays on without that breakage.
- WebRTC does not expose host addresses. Calls that never leave the local
  network can fail. Ordinary calls still use reflexive candidates.
- Third-party cookies are rejected. Cookies and site data clear on shutdown
  unless that shutdown clearing is turned off.
- uBlock Origin is force-installed from the pinned file.
- Safe Browsing stays on. That check contacts its provider. Leaving it on is
  a deliberate trade.
- The built-in password manager is off. The toolbar bookmark opens the AI-Bot
  vault at `http://127.0.0.1:8080/`.
- The content process sandbox level is locked at 4, which is the maximum on
  this platform. The launcher does not set a variable that disables it, and
  it does not create a user namespace around the engine, so the engine can
  still start its own sandbox.

No browser is perfectly safe. A page can still attack the engine. A sandbox
escape can reach the user. Disposable windows drop that window's profile when
they close. They do not make a risky page safe.

## Confinement and Disposable window

`surfos-browser` runs the engine under bubblewrap. The sandbox can see the
system libraries and the browser profile. The only home-directory path it can
write is `~/Downloads`, and only in a normal window. It does not receive the
session bus, the SSH agent, or the rest of the home directory. Downloads are
scanned by Breakwater and marked untrusted even when the scan is clean.

`surfos-browser --disposable` uses a new profile in a temporary directory, does
not mount the real Downloads folder, and deletes that directory when the
process exits. The desktop action is **Disposable window**.

Wardrobe writes the active style id, and the launcher copies that style's
`userChrome.css` into the profile. Crest, Lumen, Drift, Keel, and Nightwave
each have a theme. Nightwave is neon blue (`#00E5FF`) and pink (`#FF2E88`)
on black.

## Inside the browser

The toolbar button opens the protection dashboard. The AI-Bot sidebar is
installed and closed. Its checkbox is off. Turning it on loads
`http://127.0.0.1:8080/` in a frame. The extension has no content script, no
tab permission, and no permission to connect anywhere else. It does not read
or forward the open page. AI-Bot's own connectors, if the owner enabled them,
are separate and still do not receive the browser tab from this sidebar.

## Honest gaps

- Fedora's own repositories ship rapid-release Firefox, not ESR. Fallback
  mode installs Mozilla's `firefox-esr` RPM published for Fedora, and if that
  repository is unreachable it installs Fedora's `firefox` package. The window
  shows the SurfOS start page. This document, not the window, is where that
  package is named. The packaged engine comes from
  `.github/workflows/browser-build.yml`, which verifies the official Mozilla
  Linux x86_64 ESR tarball, overlays SurfOS branding and locked policies, and
  publishes a tarball with a SHA-256 and an ed25519 signature. The image uses
  that tarball when it is present.
- Rebasing onto a new ESR can fail if the three patches no longer apply.
  The daily job flags the version skew. It does not rebase by itself.
- Bubblewrap is the confinement. A custom SELinux domain for the engine is
  not loaded. The distribution policy still confines the user, and the
  engine's own content sandbox stays at its maximum level. RLBox, the
  WebAssembly library sandbox, stays on in the official ESR build. The
  packager checks `libxul` for the RLBox wasm2c libraries. The content
  sandbox level stays locked at 4.
- Quad9 filters some names. That is a content choice as well as a privacy one.
  The resolver is not locked.
- Safe Browsing contacts its provider.
- Keeping the upstream application id means the profile layout and signed
  add-ons match that id. The about dialog still has to say the product is not
  Firefox.
