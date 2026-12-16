#!/bin/sh
set -eu
if ! command -v python3 >/dev/null 2>&1; then
  echo "CoLib requires Python 3.9+ for macOS/Linux setup." >&2
  exit 1
fi
exec python3 "$(dirname "$0")/install.py" "$@"
