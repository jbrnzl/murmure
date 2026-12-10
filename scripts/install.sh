#!/usr/bin/env bash
# Builds the app that signs in to a real account and installs it in /Applications.
# A running copy keeps its old version until the owner restarts it.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/bundle.sh

if [ -n "$(git status --porcelain)" ]; then
  echo "Uncommitted changes: commit or stash them so the installed app matches a commit." >&2
  exit 1
fi

APP="/Applications/Murmure.app"
STAGED="target/release/Murmure.app"
IDENTITY="Developer ID Application: Johann Bournazel (8U28828DZ7)"

cargo build --release --features prod
rm -rf "$STAGED"
make_bundle target/release/murmure "$STAGED" app.murmure.Murmure Murmure Murmure
# A fixed identity lets the keychain treat every build as the same app. The hardened
# runtime keeps other processes from attaching to the app or injecting code into it.
codesign --force --options runtime --timestamp=none --sign "$IDENTITY" "$STAGED"
# Swapped in whole, so a running copy keeps the files it started from.
rm -rf "$APP.old"
if [ -e "$APP" ]; then
  mv "$APP" "$APP.old"
fi
mv "$STAGED" "$APP"
rm -rf "$APP.old"
echo "Installed $(git rev-parse --short HEAD) in $APP"
