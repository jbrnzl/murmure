#!/usr/bin/env bash
# Builds, notarizes and publishes Murmure.dmg as a GitHub release of the pushed commit.
# Needs notarization credentials stored with `xcrun notarytool store-credentials`.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/bundle.sh

REPO=jbrnzl/murmure
IDENTITY="Developer ID Application: Johann Bournazel (8U28828DZ7)"
NOTARY_PROFILE=elio
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TAG="v$VERSION"
APP="target/release/dist/Murmure.app"
DMG="target/release/Murmure.dmg"

if [ -n "$(git status --porcelain)" ]; then
  echo "Uncommitted changes: a release must match a commit." >&2
  exit 1
fi
if [ "$(git rev-parse HEAD)" != "$(git rev-parse origin/main)" ]; then
  echo "HEAD is not origin/main: push first, so the tag points at a public commit." >&2
  exit 1
fi

cargo build --release --features prod
rm -rf "$(dirname "$APP")"
make_bundle target/release/murmure "$APP" app.murmure.Murmure Murmure Murmure
codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"

ln -s /Applications "$(dirname "$APP")/Applications"
rm -f "$DMG"
hdiutil create -quiet -volname Murmure -srcfolder "$(dirname "$APP")" -fs APFS -format ULFO "$DMG"
codesign --force --timestamp --sign "$IDENTITY" "$DMG"
xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature --verbose "$DMG"

gh release create "$TAG" "$DMG" --repo "$REPO" --target "$(git rev-parse HEAD)" \
  --title "Murmure $VERSION" --notes "For Macs with an Apple chip."
echo "Published $TAG"
