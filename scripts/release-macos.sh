#!/bin/bash
# Builds Svitlo.app and packs it for a GitHub release:
#   build/Svitlo-<version>-macOS.zip  and  build/Svitlo-<version>-macOS.dmg
# Signed ad-hoc only (no Apple Developer ID / notarization), see README.
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/bundle.sh
VERSION=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" Resources/Info.plist)
NAME="Svitlo-$VERSION-macOS"

rm -f "build/$NAME.zip" "build/$NAME.dmg"
ditto -c -k --keepParent build/Svitlo.app "build/$NAME.zip"

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto build/Svitlo.app "$STAGE/Svitlo.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Svitlo $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "build/$NAME.dmg" >/dev/null

echo "$PWD/build/$NAME.zip"
echo "$PWD/build/$NAME.dmg"
