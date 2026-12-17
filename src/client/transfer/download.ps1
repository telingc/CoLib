param(
  [Parameter(Mandatory=$true)][string]$BookSlug,
  [string]$OutPath = ""
)
$ErrorActionPreference = "Stop"

$url = $env:COLIB_URL
$token = $env:COLIB_TOKEN

$credPaths = @(
  $env:COLIB_CREDENTIALS,
  (Join-Path $HOME ".colib\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\..\..\credentials.json")
)
if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  foreach ($cp in $credPaths) {
    if ($cp -and (Test-Path -LiteralPath $cp)) {
      $creds = Get-Content -LiteralPath $cp -Raw -Encoding UTF8 | ConvertFrom-Json
      if ([string]::IsNullOrWhiteSpace($url) -and $creds.url) { $url = [string]$creds.url }
      if ([string]::IsNullOrWhiteSpace($token) -and $creds.token) { $token = [string]$creds.token }
      break
    }
  }
}

if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  Write-Error "Missing CoLib credentials. Set COLIB_URL / COLIB_TOKEN or create $HOME\.colib\credentials.json"
  exit 1
}

if ($BookSlug -match '[/\\:\x00-\x1F]' -or $BookSlug.Contains('..')) {
  throw "Invalid CoLib book ID"
}
$dest = if ([string]::IsNullOrWhiteSpace($OutPath)) {
  Join-Path (Get-Location).Path "$BookSlug.pdf"
} else {
  $OutPath
}
$parent = Split-Path -Parent $dest
if (-not [string]::IsNullOrWhiteSpace($parent) -and -not (Test-Path -LiteralPath $parent)) {
  New-Item -ItemType Directory -Path $parent -Force | Out-Null
}

$id = [Uri]::EscapeDataString($BookSlug)
$endpoint = ($url.TrimEnd('/')) + "/api/books/$id/pdf"
if ($token -cnotmatch '\A[A-Za-z0-9_.~+/-]+=*\z') { throw "Invalid CoLib credential." }
$OutputEncoding = [Text.Encoding]::ASCII
# Windows PowerShell may prepend a BOM even with ASCII OutputEncoding.
$inputEncoding = [Console]::InputEncoding
try {
  if ($inputEncoding.GetPreamble().Length) { [Console]::InputEncoding = [Text.UTF8Encoding]::new($false) }
  ('header = "Authorization: Bearer ' + $token + '"') | & curl.exe -q --ssl-no-revoke --config - -fsS $endpoint -o $dest
} finally {
  if ($inputEncoding.GetPreamble().Length) { [Console]::InputEncoding = $inputEncoding }
}
if ($LASTEXITCODE -ne 0) {
  exit $LASTEXITCODE
}
Write-Output $dest
