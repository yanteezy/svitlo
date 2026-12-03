#!/bin/bash
# Builds Svitlo.app without Xcode: SwiftPM binary + Info.plist + ad-hoc signature.
# --install: also replace /Applications/Svitlo.app and relaunch it.
set -euo pipefail
cd "$(dirname "$0")/.."
swift build -c release
APP=build/Svitlo.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(swift build -c release --show-bin-path)/Svitlo" "$APP/Contents/MacOS/"
cp Resources/Info.plist "$APP/Contents/"
cp Resources/AppIcon.icns "$APP/Contents/Resources/"
codesign --force --sign - "$APP"
echo "$PWD/$APP"
if [ "${1:-}" = "--install" ]; then
    pkill -x Svitlo || true
    rm -rf /Applications/Svitlo.app
    ditto "$APP" /Applications/Svitlo.app
    open /Applications/Svitlo.app
    echo "installed /Applications/Svitlo.app"
fi
