#!/usr/bin/env bash
# Runs the integration scenarios. Needs Docker with Compose, and python3.
# Usage: ./tests/run.sh [name-filter]
# Set KEEP=1 to leave the stack running afterwards.
set -euo pipefail
cd "$(dirname "$0")"
exec python3 -I "$PWD/run_tests.py" "$@"
