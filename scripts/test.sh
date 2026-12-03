#!/bin/bash
# Command Line Tools' explicit-module build doesn't pass the Swift Testing macro plugin
# to the compiler ("plugin for module 'TestingMacros' not found"), so load it by hand.
set -euo pipefail
cd "$(dirname "$0")/.."
CLT=/Library/Developer/CommandLineTools
PLUGIN=$CLT/usr/lib/swift/host/plugins/testing/libTestingMacros.dylib
if [ "$(xcode-select -p)" = "$CLT" ] && [ -f "$PLUGIN" ]; then
    exec swift test -Xswiftc -load-plugin-library -Xswiftc "$PLUGIN" "$@"
fi
exec swift test "$@"
