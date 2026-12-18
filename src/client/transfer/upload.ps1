param(
  [Parameter(Mandatory=$true)][string]$FilePath,
  [string]$Title = "",
  [string]$Kind = "",
  [string]$NoteDate = "",
  [string]$RevisionOf = "",
  [switch]$TranscriptionConfirmed
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $FilePath)) {
  Write-Error "File not found: $FilePath"
  exit 1
}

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

$endpoint = ($url.TrimEnd('/')) + "/api/upload"
$resolved = (Resolve-Path -LiteralPath $FilePath).ProviderPath.Replace('\','/')
# curl parses commas and semicolons inside -F itself. Keep the inner quotes
# across both the legacy Windows command line and modern native argv.
$form = 'file=@"' + $resolved + '"'
if (!$PSNativeCommandArgumentPassing -or $PSNativeCommandArgumentPassing -eq 'Legacy') {
  $form = '"' + $form.Replace('"','""') + '"'
}
$curlArgs = @("-q", "--ssl-no-revoke", "--config", "-", "-fsS", "-X", "POST", $endpoint, "-F", $form)
if (-not [string]::IsNullOrWhiteSpace($Title)) { $curlArgs += @("--form-string", "title=$Title") }
if (-not [string]::IsNullOrWhiteSpace($Kind)) { $curlArgs += @("--form-string", "kind=$Kind") }
if ($NoteDate) { $curlArgs += @("--form-string", "note_date=$NoteDate") }
if ($RevisionOf) { $curlArgs += @("--form-string", "revision_of=$RevisionOf") }
if ($TranscriptionConfirmed) { $curlArgs += @("--form-string", "transcription_confirmed=true") }

# Windows PowerShell takes the pipe's BOM from Console.InputEncoding,
# independently of OutputEncoding. curl rejects a BOM before "header".
if ($token -cnotmatch '\A[A-Za-z0-9_.~+/-]+=*\z') { throw "Invalid CoLib credential." }
$OutputEncoding = [Text.Encoding]::ASCII
$inputEncoding = [Console]::InputEncoding
try {
  if ($inputEncoding.GetPreamble().Length) { [Console]::InputEncoding = [Text.UTF8Encoding]::new($false) }
  ('header = "Authorization: Bearer ' + $token + '"') | & curl.exe @curlArgs
} finally {
  if ($inputEncoding.GetPreamble().Length) { [Console]::InputEncoding = $inputEncoding }
}
exit $LASTEXITCODE
