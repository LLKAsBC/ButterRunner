#!/usr/bin/env bash
set -euo pipefail
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEVDATA_DIR="$PROJECT_DIR/.devdata"
mkdir -p "$DEVDATA_DIR/config" "$DEVDATA_DIR/data" "$DEVDATA_DIR/cache" "$DEVDATA_DIR/state"
exec distrobox enter tauri-dev -- env \
  "XDG_CONFIG_HOME=$DEVDATA_DIR/config" \
  "XDG_DATA_HOME=$DEVDATA_DIR/data" \
  "XDG_CACHE_HOME=$DEVDATA_DIR/cache" \
  "XDG_STATE_HOME=$DEVDATA_DIR/state" \
  "$PROJECT_DIR/scripts/in-container.sh" npx tauri dev "$@"
