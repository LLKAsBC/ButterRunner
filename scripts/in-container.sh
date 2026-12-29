#!/usr/bin/env bash
set -euo pipefail
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$PROJECT_DIR"
export TMPDIR="$PROJECT_DIR/.cache/tmp"
mkdir -p "$TMPDIR"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export APPIMAGE_EXTRACT_AND_RUN=1
export NO_STRIP=true
exec "$@"
