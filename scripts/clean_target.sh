#!/bin/sh
# Delete target/ after a successful build: Cargo never removes what it no longer uses (110 GB in one project).
# Does nothing in CI (rust-cache saves target/) or with KEEP_TARGET=1 (several builds in a row).
set -eu
[ -z "${CI:-}${KEEP_TARGET:-}" ] || exit 0
cd "$(dirname "$0")/.."
ROOT=$(pwd -P)
# Only a folder Cargo created.
[ ! -L target ] && [ -f target/CACHEDIR.TAG ] || exit 0
busy() {
  [ ! -d target/release-macos-src.lock ] || return 0
  pgrep -f "$ROOT/target/" >/dev/null && return 0
  for pid in $(pgrep -x cargo); do
    case $(lsof -a -p "$pid" -d cwd -Fn 2>/dev/null) in *"n$ROOT"*) return 0 ;; esac
  done
  return 1
}
if busy; then
  echo "target/ kept: a build is running or a program runs from it"
  exit 0
fi
rm -rf target
echo "target/ deleted"
