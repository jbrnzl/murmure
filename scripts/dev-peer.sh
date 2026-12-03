#!/usr/bin/env bash
# Runs a trusted second session of a test account on the local Synapse, to exercise
# verification in the dev app. It sets up cross-signing and recovery, writes the recovery
# key to .dev/recovery-key, then accepts every verification request and confirms the emoji.
# `touch .dev/recovery-key.request` makes it send a request itself.
# Usage: scripts/dev-peer.sh [alice|bob|carol]
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .dev
MURMURE_DEV_LOGIN=${1:-carol} MURMURE_DEV_PASSWORD=$(sed -n 's/^PASSWORD=//p' scripts/dev-synapse.sh) \
  cargo run --quiet --example dev_peer -- .dev/recovery-key
