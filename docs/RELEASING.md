# Releasing

A release is a git tag. The `Release` workflow (`.github/workflows/release.yml`) does the rest.

```sh
# 1. Set the version in the workspace Cargo.toml and in CHANGELOG.md, commit.
# 2. Tag it. The tag must equal the Cargo version, or the workflow stops.
git tag v0.1.0
git push origin v0.1.0
```

The workflow runs the tests, then builds:

| File | Made by |
| --- | --- |
| `metadata-here-setup-<version>-x64.exe` | Inno Setup, from `packaging/windows/metadata-here.iss` |
| `metadata-here-<version>-windows-x64.zip` | `metadata-here.exe` (app) and `metadata.exe` (command line) |
| `metadata-here-<version>-macos.dmg` | `packaging/macos/build-app.sh`, a universal `.app` |
| `SHA256SUMS.txt` | all of the above |

Running the workflow by hand (*Actions > Release > Run workflow*) builds and tests everything
but publishes nothing.

## Signing

Unsigned builds work but Windows SmartScreen and macOS Gatekeeper warn on first launch.
Signing is switched on by adding repository secrets; with none set, the workflow still succeeds.

| Secret | Purpose |
| --- | --- |
| `WINDOWS_CERT_BASE64`, `WINDOWS_CERT_PASSWORD` | A code signing certificate as a base64 `.pfx`. Signs both executables and the installer. |
| `MACOS_CERT_BASE64`, `MACOS_CERT_PASSWORD`, `MACOS_SIGN_IDENTITY` | A *Developer ID Application* certificate as base64 `.p12`, and its name. |
| `MACOS_NOTARY_APPLE_ID`, `MACOS_NOTARY_TEAM_ID`, `MACOS_NOTARY_PASSWORD` | Notarization (an app-specific password). The dmg is stapled afterwards. |

## Building locally

```sh
# Windows: needs Inno Setup 6 (iscc)
cargo build --release -p metadata-here-app -p metadata-here-cli
iscc packaging\windows\metadata-here.iss /DAppVersion=0.1.0      # writes dist\

# macOS
packaging/macos/build-app.sh 0.1.0                                # writes dist/
```

## What the installer does

- Installs per user into `%LOCALAPPDATA%\Programs\metadata`; no UAC prompt.
- Runs `metadata-here.exe --register-context-menu` when the task is ticked, and
  `--unregister-context-menu` on uninstall, so the right-click entries never outlive the program.
- Optionally adds the install folder to the user's `PATH` for the `metadata` command, and removes it again.

## Not done yet

- The Windows 11 first-level context menu needs a packaged (MSIX) app with an `IExplorerCommand`; the
  entry is under *Show more options* until then.
- No automatic updates.
- The macOS Quick Action and *Open With* have not been run on a Mac by the author of this change.
