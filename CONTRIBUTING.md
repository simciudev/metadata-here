# Contributing

- Bug fixes and small improvements: open a pull request.
- New formats, cleaning rules or UI changes: open an issue first.
- Security problems: follow [SECURITY.md](SECURITY.md). Do not open a public issue.

## Setup

Rust 1.85 or newer. Windows needs the MSVC build tools; macOS needs the Xcode command line tools.

```sh
cargo test
cargo run -p metadata-here-cli -- inspect file.jpg
cargo run -p metadata-here-app --release   # Windows and macOS only
```

exiftool and ffmpeg are optional. Building and testing do not need them.

## Checks

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

If you changed the desktop app, also run `cargo clippy -p metadata-here-app --all-targets -- -D warnings`
and `cargo test -p metadata-here-app` on Windows or macOS. CI runs these checks on every pull request.

## Rules

- No crate may use the network.
- Detect formats from the file's bytes, never from its name.
- `inspect` must find everything `sanitize` removes. The engine reads each cleaned copy again to check it.
  See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Never modify the original. Write to a temporary file and move it into place after verification.
- Reports hold file names and hashes, not full paths.

## Adding a format

1. Implement `FormatHandler` in the crate for its family (`image`, `document` or `media`) and return it from `handlers()`.
2. Add a `FileFormat` variant with its magic bytes in `FileFormat::sniff`.
3. Write tests with fixtures built in code. Do not commit sample files or use real photos and documents.
4. Add the format to the table in the README.

## Style

- `cargo fmt` decides the layout (140 columns, see `rustfmt.toml`).
- Comments say why something is the way it is, not what the next line does.
- Add a line under `Unreleased` in [CHANGELOG.md](CHANGELOG.md) for any change a user would notice.

## Pull requests

- One change per pull request.
- Write commit messages in the imperative: `Keep ICC profiles in PNG cleaning`.
- Say what changed and how you tested it. Add a screenshot for UI changes.

Contributions are licensed under [MIT OR Apache-2.0](README.md#license), like the rest of the project.
Participation is covered by the [Code of Conduct](CODE_OF_CONDUCT.md).
