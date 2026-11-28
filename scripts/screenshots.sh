#!/usr/bin/env bash
# Regenerate the README screenshots (docs/screenshots/*.jpg) with the app itself (--screenshot).
# Copies the test library (make samples) to a temporary folder, runs a real cleanup with the CLI (Claude when signed
# in, local pre-sorting when the model is there), then opens the app on it in light and dark mode.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -d samples ] || { echo "run make samples first"; exit 1; }
tmp=$(mktemp -d -t photosift-shots)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home" docs/screenshots
models="$HOME/Library/Application Support/PhotoSift/models"
[ -d "$models" ] && ln -s "$models" "$tmp/home/models"
cp -R samples "$tmp/Photos de famille"
rm -f "$tmp/Photos de famille/manifest.json"
export PHOTOSIFT_HOME="$tmp/home"
target/release/photosift scan "$tmp/Photos de famille" --vision all --lang fr >/dev/null
job=$(ls "$tmp/home/jobs" | head -1)
app=target/release/photosift-app
shot() { # name, then app arguments
  local name=$1; shift
  "$app" --lang fr --screenshot "$tmp/$name.png" "$@"
  sips -s format jpeg -s formatOptions 86 "$tmp/$name.png" --out "docs/screenshots/$name.jpg" >/dev/null
  echo "  $name"
}
shot home-dark --theme dark
shot home-light --theme light
shot review-dark --theme dark --open-job "$job"
shot review-light --theme light --open-job "$job"
shot viewer-dark --theme dark --open-job "$job" --viewer
shot wizard-light --theme light --wizard 2
cp -R samples "$tmp/Autre"
shot progress-dark --theme dark --start "$tmp/Autre"
echo "Screenshots in docs/screenshots"
