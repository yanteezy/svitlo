#!/bin/bash
# Regenerates docs/screenshots/* offline from the test fixture (fictional address, fixed 15:20).
set -euo pipefail
cd "$(dirname "$0")/.."
swift build
.build/debug/Svitlo --snapshot docs/screenshots Tests/Fixtures/dtek-2026-12-03.json
(cd windows/src-tauri && cargo test write_preview -- --ignored --quiet)
swift scripts/render-windows-preview.swift windows/src-tauri/target/windows-preview.json docs/screenshots/windows-popover.png
