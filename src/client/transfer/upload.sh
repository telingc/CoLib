#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "Usage: $0 <file.md|file.pdf> [title] [kind] [note_date] [--revision-of path] [--transcription-confirmed]" >&2
  exit 1
fi

FILE_PATH="$1"
shift
FIELDS=()
for name in title kind note_date; do
  if [ $# -eq 0 ] || [[ "$1" = --* ]]; then break; fi
  if [ -n "$1" ]; then FIELDS+=(--form-string "$name=$1"); fi
  shift
done
while [ $# -gt 0 ]; do
  case "$1" in
    --revision-of)
      if [ $# -lt 2 ] || [ -z "$2" ]; then
        echo "Missing prior raw path" >&2; exit 1
      fi
      FIELDS+=(--form-string "revision_of=$2")
      shift 2 ;;
    --transcription-confirmed)
      FIELDS+=(--form-string "transcription_confirmed=true")
      shift ;;
    *) echo "Unknown argument" >&2; exit 1 ;;
  esac
done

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
# Keep Bash 3.2's nounset option compatible with a completely empty field list.
if [ "${#FIELDS[@]}" -gt 0 ]; then ARGS+=("${FIELDS[@]}"); fi

colib_curl "${ARGS[@]}"
echo ""
