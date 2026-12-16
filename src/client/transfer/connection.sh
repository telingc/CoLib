#!/usr/bin/env bash
# Shared by upload.sh and download.sh. Keep member credentials off curl's argv.
URL="${COLIB_URL:-}"
TOKEN="${COLIB_TOKEN:-}"
CRED_FILE="${COLIB_CREDENTIALS:-${HOME}/.colib/credentials.json}"
CURL=(curl)
windows=false
case "$OSTYPE" in
  msys*|cygwin*)
    windows=true
    # Git for Windows' bundled curl transcodes multipart fields to the local
    # code page. Use the Unicode system binary for both titles and file paths.
    win_curl="$(cygpath -u "${WINDIR:-C:/Windows}")/System32/curl.exe"
    if [ -x "$win_curl" ]; then
      CURL=("$win_curl" --ssl-no-revoke)
    fi
    ;;
esac

if { [ -z "$URL" ] || [ -z "$TOKEN" ]; } && [ -f "$CRED_FILE" ]; then
  if [ "$windows" = true ]; then
    # python3 on Windows can be a Store launcher. Read the installed JSON with
    # Windows PowerShell, passing only its path through the environment.
    contents=$(COLIB_FILE="$(cygpath -am "$CRED_FILE")" powershell.exe -NoProfile -NonInteractive -Command '
      $ErrorActionPreference = "Stop"
      $c = Get-Content -LiteralPath $env:COLIB_FILE -Raw -Encoding UTF8 | ConvertFrom-Json
      [Console]::WriteLine([string]$c.url)
      [Console]::Write([string]$c.token)
    ')
    contents="${contents//$'\r'/}"
  else
    contents=$(python3 - "$CRED_FILE" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8-sig") as f:
    creds = json.load(f)
print(creds.get("url", ""))
print(creds.get("token", ""))
PY
)
  fi
  URL="${URL:-${contents%%$'\n'*}}"
  TOKEN="${TOKEN:-${contents#*$'\n'}}"
  unset contents
fi
if [ -z "$URL" ] || [ -z "$TOKEN" ]; then
  echo "Missing credentials. Set COLIB_URL/COLIB_TOKEN or create ~/.colib/credentials.json" >&2
  exit 1
fi

colib_curl() {
  printf 'Authorization: Bearer %s\n' "$TOKEN" | "${CURL[@]}" -H "@-" "$@"
}
