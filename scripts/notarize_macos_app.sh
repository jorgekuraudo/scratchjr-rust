#!/bin/bash
# Developer ID signing + Apple notarization for ScratchJr.app.
#
# Requires:
#   - A "Developer ID Application" certificate in the login keychain.
#   - A stored notarytool keychain profile, e.g.:
#       xcrun notarytool store-credentials "$SJ_NOTARY_PROFILE" \
#         --apple-id you@example.com --team-id TEAMID --password app-specific-password
# Then run:
#   SJ_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" scripts/notarize_macos_app.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/dist/ScratchJr.app"
IDENTITY="${SJ_SIGN_IDENTITY:-}"
PROFILE="${SJ_NOTARY_PROFILE:-}"
ZIP="$ROOT/dist/ScratchJr.zip"
if [[ -z "$IDENTITY" || -z "$PROFILE" ]]; then
  echo "Set SJ_SIGN_IDENTITY and SJ_NOTARY_PROFILE (see script comments)." >&2
  exit 1
fi
codesign --force --deep --options runtime --timestamp --sign "$IDENTITY" "$APP"
ditto -c -k --keepParent "$APP" "$ZIP"
xcrun notarytool submit "$ZIP" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$APP"
spctl -a -vv "$APP"
