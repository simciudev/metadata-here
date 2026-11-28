#!/usr/bin/env bash
# Builds dist/metadata.app and dist/metadata-here-<version>-macos.dmg.
#
#   packaging/macos/build-app.sh 0.1.0
#
# Universal (arm64 + x86_64) when both Rust targets are installed, otherwise native only.
# Signing and notarization are skipped unless these are set (see docs/RELEASING.md):
#   MACOS_SIGN_IDENTITY   "Developer ID Application: Name (TEAMID)"
#   MACOS_NOTARY_PROFILE  a profile saved with `xcrun notarytool store-credentials`
set -euo pipefail

VERSION="${1:?usage: build-app.sh <version>}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIST="$ROOT/dist"
APP="$DIST/metadata.app"
ICONS="$ROOT/integrations/icons"

cd "$ROOT"
rm -rf "$APP" "$DIST/icon.iconset"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# --- binary -----------------------------------------------------------------
installed="$(rustup target list --installed 2>/dev/null || true)"
if grep -q aarch64-apple-darwin <<<"$installed" && grep -q x86_64-apple-darwin <<<"$installed"; then
  cargo build --release -p metadata-here-app --target aarch64-apple-darwin
  cargo build --release -p metadata-here-app --target x86_64-apple-darwin
  lipo -create \
    "target/aarch64-apple-darwin/release/metadata-here" \
    "target/x86_64-apple-darwin/release/metadata-here" \
    -output "$APP/Contents/MacOS/metadata-here"
else
  cargo build --release -p metadata-here-app
  cp "target/release/metadata-here" "$APP/Contents/MacOS/metadata-here"
fi
chmod +x "$APP/Contents/MacOS/metadata-here"

# --- Info.plist -------------------------------------------------------------
sed "s/{{VERSION}}/$VERSION/g" "$ROOT/packaging/macos/Info.plist.in" >"$APP/Contents/Info.plist"

# --- icon: the repo ships PNGs, macOS wants an .icns --------------------------
set_icon() { sips -z "$2" "$2" "$ICONS/metadata-here-$1.png" --out "$DIST/icon.iconset/$3" >/dev/null; }
mkdir -p "$DIST/icon.iconset"
set_icon 512 16 icon_16x16.png
set_icon 512 32 icon_16x16@2x.png
set_icon 512 32 icon_32x32.png
set_icon 512 64 icon_32x32@2x.png
set_icon 512 128 icon_128x128.png
set_icon 512 256 icon_128x128@2x.png
set_icon 512 256 icon_256x256.png
set_icon 512 512 icon_256x256@2x.png
set_icon 512 512 icon_512x512.png
set_icon 512 1024 icon_512x512@2x.png
iconutil -c icns "$DIST/icon.iconset" -o "$APP/Contents/Resources/metadata-here.icns"
rm -rf "$DIST/icon.iconset"

# --- sign (optional) ----------------------------------------------------------
if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP"
  codesign --verify --strict --verbose=2 "$APP"
else
  echo "MACOS_SIGN_IDENTITY not set: the app is unsigned and Gatekeeper will warn on first launch." >&2
fi

# --- dmg ----------------------------------------------------------------------
DMG="$DIST/metadata-here-$VERSION-macos.dmg"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "metadata" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"

if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$DMG"
  if [[ -n "${MACOS_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "$DMG" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
  fi
fi

echo "$DMG"
