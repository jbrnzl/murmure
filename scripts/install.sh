#!/usr/bin/env bash
# Builds the app that signs in to a real account and installs it in /Applications.
# Run it yourself from a terminal, on a commit you chose: an agent must never run it.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/bundle.sh

if [ -n "${CLAUDECODE:-}" ]; then
  echo "This script installs the personal app; run it yourself from a terminal." >&2
  exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "Uncommitted changes: commit or stash them so the installed app matches a commit." >&2
  exit 1
fi

APP="/Applications/Murmure.app"

cargo build --release --features prod
make_bundle target/release/murmure "$APP" app.murmure.Murmure Murmure
# The hardened runtime keeps other processes from attaching to the app or injecting code into it.
codesign --force --options runtime --sign - "$APP"
echo "Installed $(git rev-parse --short HEAD) in $APP"
