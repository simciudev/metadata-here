# Changelog

## Unreleased

### Added
- Right-click menu on the file list: open, show in folder, copy path, export scan, clean, remove. Folders get the same menu.
- Open the original or the cleaned copy from the detail pane; Enter, Ctrl/⌘+R, Ctrl/⌘+Shift+C, Ctrl/⌘+Enter, Ctrl/⌘+S and Ctrl/⌘+E shortcuts.
- Drop a clean report or a scan `.json` on the app to check its signature, compare the file beside it, or summarise what a scan found.
- Export a scan of the selected files as JSON (the same shape as `metadata inspect --json`).
- Settings are remembered between launches.
- "Keep the original as name.original.ext" when replacing originals.
- Explorer entry on the empty space inside a folder; the entry and its parent keys are removed cleanly.
- Windows installer (Inno Setup), portable zip, macOS `.app` and `.dmg` builds, and a release workflow with optional signing and notarization.
- OpenDocument files (ODT, ODS, ODP and their templates) are inspected and cleaned.
- macOS *Open With* support (documents arrive as file URLs).
- Windows version details in the executable's properties.

### Fixed
- A drive root passed by Explorer (`"C:\"`) is understood.
