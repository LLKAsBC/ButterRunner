#!/usr/bin/env bash
set -euo pipefail
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

PROXY_ARGS=()
if [ -n "${HTTPS_PROXY:-}" ]; then
  PROXY_ARGS+=("HTTPS_PROXY=$HTTPS_PROXY")
fi
if [ -n "${HTTP_PROXY:-}" ]; then
  PROXY_ARGS+=("HTTP_PROXY=$HTTP_PROXY")
fi
if [ -n "${ALL_PROXY:-}" ]; then
  PROXY_ARGS+=("ALL_PROXY=$ALL_PROXY")
fi

# 1. Build frontend and Tauri AppImage inside the local tauri-dev distrobox container.
distrobox enter tauri-dev -- env "PROJECT_DIR=$PROJECT_DIR" "${PROXY_ARGS[@]}" "$PROJECT_DIR/scripts/in-container.sh" bash -lc '
  set -euo pipefail
  if [ -f "$PROJECT_DIR/scripts/validate-recipes.py" ]; then
    python3 "$PROJECT_DIR/scripts/validate-recipes.py"
  fi
  npm run build
  npx tauri build --bundles appimage "$@"
' _ "$@"

# 2. Generate SHA-256 checksum alongside the latest AppImage artifact.
BUNDLE_DIR="$PROJECT_DIR/src-tauri/target/release/bundle/appimage"
APPIMAGE_PATH="$(ls -1t "$BUNDLE_DIR"/*.AppImage 2>/dev/null | head -n 1 || true)"
if [ -z "$APPIMAGE_PATH" ]; then
  echo "错误：未在 $BUNDLE_DIR 找到生成的 AppImage 文件。" >&2
  exit 1
fi

(
  cd "$BUNDLE_DIR"
  sha256sum "$(basename "$APPIMAGE_PATH")" > "$(basename "$APPIMAGE_PATH").sha256"
)

SIZE_HUMAN="$(du -h "$APPIMAGE_PATH" | cut -f1)"
echo "构建完成：$APPIMAGE_PATH ($SIZE_HUMAN)"
echo "校验文件：${APPIMAGE_PATH}.sha256"
