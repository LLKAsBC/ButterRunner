#!/usr/bin/env bash
set -euo pipefail
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$PROJECT_DIR/.devdata/ButterRunner"
exec distrobox enter tauri-dev -- "$PROJECT_DIR/scripts/in-container.sh" npx tauri dev "$@"
