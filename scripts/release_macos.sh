#!/bin/sh
# macOS files of a release, built on this Mac: a macOS runner minute counts ten times in a private repository.
#   scripts/release_macos.sh [tag] [--upload]
# The .dmg goes to dist/<tag>/. Needs cargo-packager.
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
TAG=
UPLOAD=0
for arg in "$@"; do
  case $arg in
    --upload) UPLOAD=1 ;;
    v*) TAG=$arg ;;
    *) echo "usage: scripts/release_macos.sh [tag] [--upload]" >&2; exit 2 ;;
  esac
done
[ "$(uname)" = Darwin ] || { echo "✗ Run this on a Mac." >&2; exit 1; }
: "${TAG:=v$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || { echo "✗ No local tag $TAG" >&2; exit 1; }
if [ $UPLOAD = 1 ] && [ "$(git ls-remote origin "refs/tags/$TAG^{}" "refs/tags/$TAG" | tail -1 | cut -f1)" != "$(git rev-parse "$TAG^{commit}")" ]; then
  echo "✗ Tag absent from origin, or different there: $TAG" >&2; exit 1
fi

# The tag's own sources, whatever is uncommitted here. Its build cache is kept between releases.
SRC=$ROOT/target/release-macos-src
CACHE=$ROOT/target/release-macos
finish() {
  cd "$ROOT"
  [ ! -d "$SRC/target" ] || mv "$SRC/target" "$CACHE"
  git worktree remove --force "$SRC" 2>/dev/null || true
}
mkdir -p "$ROOT/target"
mkdir "$SRC.lock" 2>/dev/null || { echo "✗ $SRC.lock" >&2; exit 1; }
trap 'finish; rmdir "$SRC.lock"' EXIT
trap 'exit 130' INT TERM
finish # left by an interrupted run
git worktree add --quiet --detach "$SRC" "$TAG"
[ ! -d "$CACHE" ] || mv "$CACHE" "$SRC/target"
OUT=$ROOT/dist/$TAG
rm -rf "$OUT"
mkdir -p "$OUT"
cd "$SRC"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ "$TAG" = "v$VERSION" ] || { echo "✗ $TAG ≠ Cargo.toml $VERSION" >&2; exit 1; }

make check
# Same as the release workflow: these builds look for newer releases and update themselves.
PHOTOSIFT_CHANNEL=release make bundle
cp target/release/packages/*_"$VERSION"_*.dmg "$OUT/"
(cd "$OUT" && for f in *.dmg; do shasum -a 256 "$f" > "$f.sha256"; done)

ls -l "$OUT"
[ $UPLOAD = 1 ] || { echo "Built, nothing uploaded (--upload to publish)."; exit 0; }
gh release upload "$TAG" "$OUT"/* --clobber
# The release stays a draft until every system is there: installed copies announce it once published.
PUBLISHED=$(gh release view "$TAG" --json assets --jq '.assets[].name')
MISSING=
for suffix in .exe.sha256 .deb.sha256 .AppImage.sha256; do
  echo "$PUBLISHED" | grep -q -- "$suffix\$" || MISSING="$MISSING $suffix"
done
if [ -z "$MISSING" ]; then
  gh release edit "$TAG" --draft=false
else
  echo "⚠ Uploaded, left as a draft. Once these are there too:$MISSING : gh release edit $TAG --draft=false"
fi
