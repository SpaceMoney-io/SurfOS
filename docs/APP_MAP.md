# Application map

SurfOS launchers use original names. Several upstream projects require an
unofficial rebuild before their binaries may ship under a different name.
Those rows are marked **rebuild**. Wrapper rows install the upstream
Flatpak unchanged and only change the launcher. The in-application title
stays the upstream name until a rebuild exists.

Harbor refuses to launch a rebuild-marked program by its upstream command
unless the image is a developer image. Production looks for the SurfOS
binary (`surfos-browser`, `gull`, `quill-bin`, `abacus-bin`, `deck-bin`, `ripple-bin`).

| SurfOS name | Role | Default format | Also opens | Kind | Upstream, for attribution |
| --- | --- | --- | --- | --- | --- |
| Quill | Word processor | .docx | .odt, .pdf, .txt | rebuild | LibreOffice Writer |
| Abacus | Spreadsheet | .xlsx | .ods, .csv, .pdf | rebuild | LibreOffice Calc |
| Deck | Slides | .pptx | .odp, .pdf | rebuild | LibreOffice Impress |
| Brine | Image editor | .png | .jpg, .psd, .tif, .webp | wrapper | GIMP |
| Pigment | Drawing | .png | .jpg, .psd | wrapper | Krita |
| Contour | Vector drawing | .svg | .pdf, .png | wrapper | Inkscape |
| Folio | Page layout | .pdf | .sla | wrapper | Scribus |
| Parchment | PDF reading and annotation | .pdf | .pdf | wrapper | Okular |
| Reelcut | Video editor | .mp4 | .mkv, .webm | wrapper | Kdenlive |
| Ripple | Audio editor | .wav | .flac, .mp3, .ogg | rebuild | Audacity |
| SurfOS Browser | Web browser | html | .pdf | rebuild | Mozilla Firefox ESR, independent branding |
| Gull | Mail | .eml | .mbox | rebuild | Mozilla Thunderbird, unofficial branding |
| Jot | Plain text | .txt | .txt | native | SurfOS |
| Daub | Quick painting | .png | .jpg | wrapper | KolourPaint |
| Cask | File manager | folders | user document folders only | wrapper | Dolphin |
| Sounding | Terminal | — | — | platform | Konsole, on the host session |
| Tally | Calculator | — | — | wrapper | KCalc |
| Spool | Media player | .mp4 | .mkv, .mp3, .flac | wrapper | Haruna |
| Helm | Settings | — | — | native | SurfOS |
| Harbor | App center | — | — | native | SurfOS |
| Breakwater | Security center | — | — | native | SurfOS |
| Wardrobe | Style switcher | — | — | native | SurfOS |
| Drydock | Encrypted backup | restic repo | documents and media | native | restic |
| Tide | Signed updates | — | — | native | SurfOS, not a store app |
| Flagon | Windows applications | .exe | .msi | wrapper | Bottles, with Wine and Proton |

Flagon runs most Windows applications. Some programs that depend on kernel
anti-cheat or special drivers will not work. It is a Flatpak sandbox: the
host filesystem and the whole home directory stay hidden, and only the
document, download, desktop, and picture folders are visible.

## Trademark and branding rules

- Do not ship Mozilla Firefox or Thunderbird branding on a modified build.
  SurfOS Browser is a Gecko fork of Firefox ESR. Its name, icon, and about
  dialog are SurfOS. `browser/mozconfig` selects `browser/branding/surfos`,
  turns telemetry, studies, the crash reporter, and the updater off at build
  time, and does not enable official branding. Policies in
  `browser/policies/policies.json` lock the runtime protections. The policy
  schema still uses the upstream key names. See [BROWSER.md](BROWSER.md).
- LibreOffice branding stays on unmodified builds. Quill, Abacus, and Deck
  need a rebuilt package whose `bootstrap.ini` uses `ProductKey=Quill` and
  whose default filters are the OOXML filters in
  `apps/rebrand/libreoffice/registrymodifications.xcu`. Those filter
  identifiers contain the upstream names of the formats; they are not shown
  as product titles.
- Audacity's name and logo are trademarks of its publisher. Ripple must be
  rebuilt before a public image uses that launcher.
- GIMP, Krita, Inkscape, Scribus, Kdenlive, Okular, Dolphin, Konsole, KCalc,
  KolourPaint, and Haruna may be installed unmodified. Their SurfOS names
  are launcher labels. Give the upstream project credit; do not present a
  modified build under the upstream name.
- This project is not affiliated with Microsoft or Adobe. It does not ship
  their code, logos, icons, wallpapers, sounds, or fonts. `.docx`, `.xlsx`,
  `.pptx`, and `.psd` are interoperability formats. `.psd` import and export
  depends on Brine and Pigment.

## Permissions

Harbor rejects catalog entries that request `host`, `home`, or a privileged
socket. Install plans add `--nofilesystem=host` and `--nofilesystem=home`.
Office and creative apps see the matching `xdg-*` folders. SurfOS Browser
sees Downloads. Opening other files goes through the desktop portal.

Sounding is the one interactive terminal on the host session. A sandboxed
terminal cannot host the system tools. It has no privilege helper.

## Formats

New documents from Quill, Abacus, and Deck default to `.docx`, `.xlsx`, and
`.pptx` so they open on other computers. Brine and Pigment default to
`.png` and can read and write layered `.psd` files when the upstream editor
supports that filter. Contour defaults to `.svg`. Reelcut and Spool default
to `.mp4`. Ripple defaults to `.wav`.
