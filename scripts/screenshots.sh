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
data="$HOME/Library/Application Support/PhotoSift"
[ -d "$data/models" ] && ln -s "$data/models" "$tmp/home/models"
# how Claude is reached (settings): the subscription or the API key
for f in claude.json api-key; do if [ -f "$data/$f" ]; then ln -s "$data/$f" "$tmp/home/$f"; fi; done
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
# the settings with a stand-in Claude Code and an example account (never the real one)
mkdir -p "$tmp/fake"
printf '#!/bin/sh\necho %s\n' "'{\"loggedIn\":true,\"authMethod\":\"claude.ai\",\"subscriptionType\":\"max\",\"email\":\"vous@exemple.fr\"}'" >"$tmp/fake/claude"
chmod +x "$tmp/fake/claude"
rm -f "$tmp/home/claude.json"
echo '{"mode": "subscription"}' >"$tmp/home/claude.json"
PHOTOSIFT_CLAUDE="$tmp/fake/claude" shot settings-light --theme light --settings
echo "Screenshots in docs/screenshots"
