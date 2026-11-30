#!/bin/bash
# Construit dist/Reemote.dmg à partir d'un binaire compilé.
# Usage : packaging/macos/make-dmg.sh <binaire> [version]
set -euo pipefail
BIN="$1"
VERSION="${2:-2026.11.30.0}"
OUT=dist
APP="$OUT/Reemote.app"

rm -rf "$APP" "$OUT/Reemote.dmg"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/reemote"
chmod +x "$APP/Contents/MacOS/reemote"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
sed "s/__VERSION__/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

# Signature « ad hoc » (gratuite). Pour supprimer l'avertissement Gatekeeper, il faut
# un compte Apple Developer : signer avec "Developer ID Application" puis notariser.
codesign --force --deep --sign "${MACOS_SIGN_IDENTITY:--}" "$APP"

STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Reemote" -srcfolder "$STAGE" -ov -format UDZO "$OUT/Reemote.dmg"
rm -rf "$STAGE"
echo "Créé : $OUT/Reemote.dmg"
