#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "Usage: $0 <file.md|file.pdf> [title] [kind] [note_date for Markdown]" >&2
  exit 1
fi

FILE_PATH="$1"
TITLE="${2:-}"
KIND="${3:-}"
NOTE_DATE="${4:-}"

if [ ! -f "$FILE_PATH" ]; then
  echo "File not found: $FILE_PATH" >&2
  exit 1
fi

source "$(dirname -- "$0")/connection.sh"
if [ "$windows" = true ]; then FILE_PATH=$(cygpath -am "$FILE_PATH"); fi
ENDPOINT="${URL%/}/api/upload"

# Escape curl's own form parser in addition to the shell.
FORM_PATH="${FILE_PATH//\\/\\\\}"
FORM_PATH="${FORM_PATH//\"/\\\"}"
ARGS=(-fsS -X POST "$ENDPOINT" -F "file=@\"$FORM_PATH\"")
[ -n "$TITLE" ] && ARGS+=(--form-string "title=$TITLE")
[ -n "$KIND" ] && ARGS+=(--form-string "kind=$KIND")
[ -n "$NOTE_DATE" ] && ARGS+=(--form-string "note_date=$NOTE_DATE")

colib_curl "${ARGS[@]}"
echo ""
