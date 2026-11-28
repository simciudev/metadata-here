## Changes

Fixes #

## Testing

Files, formats and platform used. Screenshot for UI changes.

## Checklist

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test` (and `cargo test -p metadata-here-app` if the app changed)
- [ ] No network access added, no sample files with personal data
- [ ] For a format change: `inspect` still finds everything `sanitize` removes
- [ ] `CHANGELOG.md` updated under `Unreleased`, if users will notice
