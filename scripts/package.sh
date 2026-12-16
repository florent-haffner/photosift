#!/usr/bin/env bash
# Build the installers of this system into target/release/packages/: .app and .dmg (macOS), .deb and AppImage
# (Linux), setup .exe (Windows), with the GPU library (WebGPU / Dawn) inside.
#   scripts/package.sh [cargo features, comma separated]
# Needs cargo-packager (cargo install cargo-packager --locked).
set -euo pipefail
cd "$(dirname "$0")/.."
features=${1:-}
case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  *) os=windows ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# Home folder paths (sources, cargo registry) become `~` in the binaries: none ships with the installers.
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=~"
cargo build --release -p photosift-app ${features:+--features "$features"}
# The ONNX Runtime build leaves the GPU library next to the binaries; stage it where the configs look.
mkdir -p target/release/gpu
cp target/release/libwebgpu_dawn.dylib target/release/libwebgpu_dawn.so target/release/webgpu_dawn.dll \
  target/release/gpu/ 2>/dev/null || true
# the configuration goes in as a JSON string: its relative paths are then read from the repository root
cargo packager --release --config "$(sed "s/@VERSION@/$version/" "packaging/$os.json")"
ls -la target/release/packages
