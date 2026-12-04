#!/usr/bin/env bash
# Build the DataFactory desktop app and launch it.
# Usage: ./build.sh [file.json ...]   (extra args are passed to the app)
set -euo pipefail

cd "$(dirname "$0")"

cargo build -p datafactory-app
exec target/debug/datafactory "$@"
