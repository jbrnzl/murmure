#!/usr/bin/env bash
# Builds the dev app and opens it signed in as a test account of the local Synapse
# (start it with scripts/dev-synapse.sh up). Usage: scripts/dev-app.sh [alice|bob|carol]
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/bundle.sh

USER_NAME=${1:-alice}
PASSWORD=$(sed -n 's/^PASSWORD=//p' scripts/dev-synapse.sh)
APP="target/debug/Murmure Dev.app"

cargo build
pkill -f "$APP/Contents/MacOS/murmure" || true
make_bundle target/debug/murmure "$APP" dev.murmure.app "Murmure Dev" MurmureDev
codesign --force --sign - "$APP"
# Without saved window state, a crash never leaves a "reopen windows?" dialog for the next launch.
mkdir -p .dev
open --stderr "$PWD/.dev/dev-app.log" \
  --env MURMURE_DEV_LOGIN="$USER_NAME" --env MURMURE_DEV_PASSWORD="$PASSWORD" \
  ${MURMURE_APPEARANCE:+--env MURMURE_APPEARANCE="$MURMURE_APPEARANCE"} \
  "$APP" --args -ApplePersistenceIgnoreState YES
