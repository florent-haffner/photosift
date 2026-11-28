#!/usr/bin/env bash
# Build the installer of this system (target/release/bundle/), with the GPU library (WebGPU / Dawn) inside.
#   scripts/bundle.sh [cargo features, comma separated]
# The library is produced by the ONNX Runtime build next to the binaries; it is staged in app/bundle/lib so that
# Tauri copies it into the installer (copying it from target/release onto itself fails on Windows).
set -euo pipefail
cd "$(dirname "$0")/.."
features=${1:-}
case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) os=windows ;;
esac
cargo build --release -p photosift-app ${features:+--features "$features"}
mkdir -p app/bundle/lib
cp target/release/libwebgpu_dawn.dylib target/release/libwebgpu_dawn.so target/release/webgpu_dawn.dll \
  app/bundle/lib/ 2>/dev/null || true
ls app/bundle/lib
cd app
npx --yes @tauri-apps/cli@2 build --ci --config "bundle/$os.json" ${features:+--features "$features"}
