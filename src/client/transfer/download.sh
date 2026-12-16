#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "Usage: $0 <book_slug> [out_path]" >&2
  exit 1
fi

BOOK_SLUG="$1"
if [[ -z "$BOOK_SLUG" || "$BOOK_SLUG" == *[/:\\\\]* || "$BOOK_SLUG" == *..* ]]; then
  echo "Invalid CoLib book ID" >&2
  exit 1
fi
OUT_PATH="${2:-./${BOOK_SLUG}.pdf}"

source "$(dirname -- "$0")/connection.sh"
mkdir -p -- "$(dirname -- "$OUT_PATH")"
if [ "$windows" = true ]; then OUT_PATH=$(cygpath -am "$OUT_PATH"); fi

# A slug is one URL segment. Escape by UTF-8 byte, including ? and #.
encode_id() {
  local LC_ALL=C i char
  for ((i=0; i<${#1}; ++i)); do
    char="${1:i:1}"
    case "$char" in
      [a-zA-Z0-9._~-]) printf '%s' "$char" ;;
      *) printf '%%%02X' "'$char" ;;
    esac
  done
}
ENDPOINT="${URL%/}/api/books/$(encode_id "$BOOK_SLUG")/pdf"
colib_curl --globoff -fsS "$ENDPOINT" -o "$OUT_PATH"
echo "$OUT_PATH"
