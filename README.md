# metadata

![metadata: see what your files reveal, then remove it, without uploading anything](docs/assets/social-preview.png)

![version 0.1.0](https://badges.mscode.pl/badge/version/0.1.0/blue) ![Rust 1.85+](https://badges.mscode.pl/badge/rust/1.85%2B/DEA584) ![license MIT or Apache-2.0](https://badges.mscode.pl/badge/license/MIT%20OR%20Apache-2.0/blue) ![platforms Windows and macOS](https://badges.mscode.pl/badge/platform/Windows%20%7C%20macOS/gray)

metadata finds and removes hidden metadata (GPS location, camera and device details, authors,
timestamps, editing software, AI labels, thumbnails, embedded attachments and scripts) from images,
PDFs, Office documents, audio and video. It is a native app for Windows and macOS, written in Rust
with [GPUI](https://gpui.rs). Everything runs on your device.

- **Inspect** any file and see its metadata grouped by what it reveals.
- **Clean** one file or whole folders in parallel. Originals stay untouched unless you choose to replace them.
- **Verified by a second read**: every cleaned copy is parsed again (and by exiftool, if installed) before it is saved.
- **Signed reports**: each clean produces a JSON report with input and output SHA-256 hashes, signed with an Ed25519 key that never leaves your device.
- **Right-click** any supported file or folder in Explorer or Finder and choose *Inspect with metadata*. Inside the app, right-click a row to open the file, show it in its folder, copy its path, export a scan or clean it.
- **Check reports and scans**: drop a report or scan `.json` on the window to see whether its signature is valid and whether the file next to it still matches.

## Status

Version 0.1.0. The builds are not code-signed, so Windows SmartScreen and macOS Gatekeeper warn on
first launch (see [Install](#install)). There are no automatic updates.

## Install

Download the latest release from the Releases page. Every release lists SHA-256 checksums in
`SHA256SUMS.txt`, so you can check the download.

- **Windows**: `metadata-here-setup-<version>-x64.exe` installs for the current user (no administrator
  rights), adds a Start menu entry and, if you leave the box ticked, the right-click entry. Uninstalling
  removes it again. SmartScreen will say *Windows protected your PC*: choose **More info**, then
  **Run anyway**. A portable `.zip` with `metadata-here.exe` and the `metadata.exe` command-line tool
  is also published.
- **macOS**: open `metadata-here-<version>-macos.dmg` and drag the app to Applications. The first time,
  right-click the app and choose **Open**, then confirm. Then turn on *Show in Finder Quick Actions* in
  the app's settings. Finder's *Open With* also lists metadata.

See [docs/RELEASING.md](docs/RELEASING.md) for how releases are built.

## Using the app

| | Windows | macOS |
| --- | --- | --- |
| Add files | Ctrl+O, drop, or *Add files* | ⌘O |
| Open the selected file | Enter | Enter |
| Show it in its folder | Ctrl+R | ⌘R |
| Copy its path | Ctrl+Shift+C | ⌘⇧C |
| Clean the selection | Ctrl+Enter | ⌘Enter |
| Save the clean report | Ctrl+S | ⌘S |
| Export a scan as JSON | Ctrl+E | ⌘E |
| Remove from the list | Delete | Delete |

What you choose in the settings and the clean dialog (where copies go, color profile, orientation,
keeping a backup) is remembered between launches. When you replace originals, the app can first save
each one as `name.original.ext`.

## Supported formats

| Format | Removes |
| --- | --- |
| JPEG | EXIF, GPS, XMP, IPTC, ICC, thumbnails, C2PA, comments |
| PNG · WebP · GIF | Text chunks, XMP, EXIF, comments, C2PA |
| TIFF | EXIF, GPS, XMP, IPTC |
| PDF | Info, XMP, app data, thumbnails, attachments, scripts, comment authors, old revisions |
| DOCX · XLSX · PPTX | Document properties, authors, timestamps, comment and revision authors, leaked paths |
| ODT · ODS · ODP | Author, dates, generator and user-defined fields, template path, thumbnail, tracked-change and comment authors, printer settings |
| MP4 · MOV · MKV · WebM | Tags, chapters, timestamps; subtitles and data (GPS) streams when ffmpeg is installed |
| MP3 · FLAC · OGG · WAV · M4A | Tags, comments, cover art, chapters |

Orientation is kept by default so photos are not shown sideways; color profiles can be kept on request.

AI detection reads what a file declares about itself (IPTC digital source type, C2PA manifests,
generator software, prompt text chunks). It cannot tell whether an unlabeled file was generated,
and C2PA signatures are reported as present, not validated.

## Privacy

- The engine makes no network connections.
- Reports hold file names and hashes, not full folder paths.
- exiftool and ffmpeg are used only if you already have them installed.

## Command line

```sh
metadata inspect photo.jpg
metadata clean ~/Pictures/trip --reports ./reports
metadata clean contract.pdf --in-place
metadata verify reports/photo.clean.jpg.report.json --file photo.clean.jpg
metadata info
```

## Optional tools

metadata is a single binary with no runtime dependencies. If [exiftool](https://exiftool.org) or
[ffmpeg](https://ffmpeg.org) is on your `PATH` (or set via `METADATA_HERE_EXIFTOOL` /
`METADATA_HERE_FFMPEG`), it uses exiftool as an independent second reader and ffmpeg to drop subtitle
and GPS data tracks from videos.

## Building from source

Requires Rust 1.85 or newer. On Windows you need the MSVC build tools; on macOS, Xcode.

```sh
cargo test                                          # engine, format crates and CLI
cargo run -p metadata-here-cli -- inspect file.jpg
cargo run -p metadata-here-app --release            # desktop app
```

The desktop app adds itself to the context menu from its settings, or with
`metadata-here --register-context-menu` (and `--unregister-context-menu`). On Windows 11 the entry is
under *Show more options*.

Installers are built by `packaging/windows/metadata-here.iss` (Inno Setup) and
`packaging/macos/build-app.sh`; see [docs/RELEASING.md](docs/RELEASING.md).

The engine is described in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), including how to add a format.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks and the rules the code keeps. Please follow the
[Code of Conduct](CODE_OF_CONDUCT.md). Report security problems through [SECURITY.md](SECURITY.md), not in
a public issue.

## Changelog

Changes for each version are listed in [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option. The bundled Geist font is under the SIL Open Font License; the icons are MIT-licensed
Hugeicons (see `crates/metadata-here-app/assets/`).
