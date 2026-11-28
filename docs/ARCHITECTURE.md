# Architecture

metadata is a Cargo workspace. The engine knows nothing about specific formats,
and every format family lives in its own crate behind one trait.

```mermaid
flowchart LR
    app[metadata-here-app<br/>GPUI desktop app] --> facade[metadata-here<br/>default engine]
    cli[metadata-here-cli<br/>command line] --> facade
    facade --> core[metadata-here-core<br/>engine, model, reports]
    facade --> image[metadata-here-image]
    facade --> document[metadata-here-document]
    facade --> media[metadata-here-media]
    image --> core
    document --> core
    media --> core
```

## Crates

| Crate | Responsibility |
| --- | --- |
| `metadata-here-core` | Format sniffing, the `FormatHandler` trait, the `Engine`, metadata model and categories, XMP parsing, AI/C2PA assessment, signed reports, optional exiftool/ffmpeg discovery |
| `metadata-here-image` | JPEG, PNG, WebP, GIF, TIFF |
| `metadata-here-document` | PDF, DOCX, XLSX, PPTX |
| `metadata-here-media` | MP3, FLAC, OGG, WAV, M4A, MP4, MOV, MKV, WebM |
| `metadata-here` | Registers every bundled handler and builds the default engine |
| `metadata-here-cli` | `metadata inspect / clean / verify / info` |
| `metadata-here-app` | Native desktop app, single instance, Explorer and Finder integration |

## Cleaning a file

1. The file is memory-mapped, so multi-gigabyte videos are never copied into RAM.
2. The format is sniffed from its bytes, never from its extension.
3. The handler lists metadata (`inspect`). When exiftool is installed it is used as an extra reader.
4. The handler streams a cleaned copy into a temporary file in the destination folder (`sanitize`).
5. The cleaned copy is read again by the same handler and, when available, by exiftool. If it no longer parses as the same format, it is discarded and nothing is written.
6. The temporary file is atomically moved into place: beside the original, over it, or into a chosen folder.
7. A report lists what was removed, what remains and what was intentionally kept (color profile, orientation), with SHA-256 hashes of input and output, signed with an Ed25519 key that is created on first use and stays on the device.

`Engine::inspect_all` and `Engine::clean_all` process batches in parallel with rayon.

## Adding a format

Implement `FormatHandler` in the crate for its family, return it from that crate's `handlers()`,
add a variant to `FileFormat` with its magic bytes in `FileFormat::sniff`, and add tests that
build fixtures in code. `inspect` must detect everything `sanitize` removes, because the engine's
verification relies on it.

## Privacy guarantees

- No crate performs network I/O.
- Originals are never modified unless the person chooses "Replace original", and even then only after the cleaned copy passed verification.
- Reports contain file names and hashes, never full paths.
