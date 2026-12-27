#!/bin/bash
# Build ScratchJr.app (ad-hoc signed) with bundled assets and camera helper.
# Stages the bundle in a temp directory so managed-folder FinderInfo xattrs do
# not break codesign, then moves it into ./dist.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
cargo build --release "$@"
STAGE="$(mktemp -d /tmp/scratchjr-app.XXXXXX)"
trap 'rm -rf "$STAGE"' EXIT
APP="$STAGE/ScratchJr.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/scratchjr-rust "$APP/Contents/MacOS/scratchjr-rust"
ditto --norsrc assets "$APP/Contents/Resources/assets"
ditto --norsrc native/CameraCapture.app "$APP/Contents/Resources/CameraCapture.app"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>ScratchJr</string>
  <key>CFBundleDisplayName</key><string>ScratchJr</string>
  <key>CFBundleIdentifier</key><string>com.hyx.scratchjr-rust</string>
  <key>CFBundleExecutable</key><string>scratchjr-rust</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1.0.0</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>ScratchJr uses the camera to take photos for the paint editor.</string>
</dict>
</plist>
PLIST
find "$APP" \( -name ".DS_Store" -o -name "._*" \) -delete
xattr -cr "$APP" 2>/dev/null || true
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
mkdir -p "$ROOT/dist"
rm -rf "$ROOT/dist/ScratchJr.app" "$ROOT/dist/ScratchJr.app.zip"
# Zip from a metadata-clean copy before moving the bundle into a managed folder.
ZIPTMP="$(mktemp -d /tmp/scratchjr-zip.XXXXXX)"
ditto --norsrc --noextattr --noqtn --noacl "$APP" "$ZIPTMP/ScratchJr.app"
find "$ZIPTMP/ScratchJr.app" -name '._*' -delete
(cd "$ZIPTMP" && COPYFILE_DISABLE=1 zip -r -y -q "$ROOT/dist/ScratchJr.app.zip" ScratchJr.app)
rm -rf "$ZIPTMP"
mv "$APP" "$ROOT/dist/ScratchJr.app"
xattr -d com.apple.FinderInfo "$ROOT/dist/ScratchJr.app" 2>/dev/null || true
echo "Built and ad-hoc signed: $ROOT/dist/ScratchJr.app"
echo "Archive: $ROOT/dist/ScratchJr.app.zip"
