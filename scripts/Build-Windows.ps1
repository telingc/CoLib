# Build on the release operator's Windows PC. The per-site private RSA key
# stays encrypted for this Windows account. Never send it to the service.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Url,
    [Parameter(Mandatory=$true)][string]$OutDir,
    [string]$Binary,
    [string]$LabHome,
    [switch]$InitializePublisher
)
$ErrorActionPreference = "Stop"
if (!$Binary) { $Binary = Join-Path $PSScriptRoot "..\target\release\colib.exe" }
$Binary = (Resolve-Path -LiteralPath $Binary).ProviderPath
Add-Type -AssemblyName System.Security
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$utf8 = New-Object Text.UTF8Encoding($false)
$Url = $Url.TrimEnd("/")
$site = [uri]$Url
if ($site.UserInfo -or $site.Query -or $site.Fragment -or $site.AbsolutePath -ne "/" -or $Url -cnotmatch '^https?://[a-zA-Z0-9.-]+(:[0-9]{1,5})?$') { throw "Use a site origin." }
$lab = ![string]::IsNullOrWhiteSpace($LabHome)
if ($lab) {
    if ($Url -cnotmatch '^http://127\.0\.0\.1:\d{1,5}$') { throw "A simulation must use 127.0.0.1." }
    $LabHome = [IO.Path]::GetFullPath($LabHome)
    if (![IO.File]::Exists((Join-Path $LabHome ".colib-simulation"))) { throw "Missing simulation marker." }
} elseif ($site.Scheme -ne "https" -or $site.IsLoopback) { throw "A production release requires HTTPS." }
$dest = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutDir)).FullName
$work = [IO.Directory]::CreateDirectory((Join-Path $dest (".build-"+[guid]::NewGuid().ToString("N")))).FullName
$sha = [Security.Cryptography.SHA256]::Create()
function Get-CoLibHash([byte[]]$Bytes) {
    return [BitConverter]::ToString($sha.ComputeHash($Bytes)).Replace("-","").ToLowerInvariant()
}
function Get-CoLibFileHash([string]$Name) {
    return Get-CoLibHash ([IO.File]::ReadAllBytes((Join-Path $work $Name)))
}
$csp = New-Object Security.Cryptography.CspParameters(24)
$csp.Flags = [Security.Cryptography.CspProviderFlags]::CreateEphemeralKey
$rsa = [Security.Cryptography.RSACryptoServiceProvider]::new(3072,$csp)
$rsa.PersistKeyInCsp = $false
try {
    if (!$lab) {
        $entropy = $utf8.GetBytes("CoLib-Release-v1|"+$Url)
        $keys = Join-Path $HOME ".colib-publisher"
        $file = Join-Path $keys ((Get-CoLibHash $entropy)+".dpapi")
        if ([IO.File]::Exists($file)) {
            $secret = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($file),$entropy,"CurrentUser")
            try { $rsa.ImportCspBlob($secret) } finally { [Array]::Clear($secret,0,$secret.Length) }
        } elseif ($InitializePublisher) {
            [IO.Directory]::CreateDirectory($keys) | Out-Null
            $secret = $rsa.ExportCspBlob($true)
            try { $locked = [Security.Cryptography.ProtectedData]::Protect($secret,$entropy,"CurrentUser") }
            finally { [Array]::Clear($secret,0,$secret.Length) }
            $writer = [IO.File]::Open($file,"CreateNew","Write","None")
            try { $writer.Write($locked,0,$locked.Length) } finally { $writer.Dispose() }
        } else { throw "No publisher key for this Windows user and site. Do not silently rotate a release key." }
    }
    $pub = $rsa.ToXmlString($false)
    # Build from embedded inputs only, using an empty prompt directory.
    & $Binary --data-dir "$work\empty" export-kit --url $Url --out "$work\client.zip"
    if ($LASTEXITCODE -ne 0) { throw "export-kit failed" }
    $zip = [IO.Compression.ZipFile]::OpenRead("$work\client.zip")
    try {
        $reader = [IO.StreamReader]::new($zip.GetEntry("client.json").Open(),$utf8)
        try { $bundle = $reader.ReadToEnd() } finally { $reader.Dispose() }
        $reader = [IO.StreamReader]::new($zip.GetEntry("install.ps1").Open(),$utf8)
        try { $ps = $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $zip.Dispose() }
    # Updaters deployed through v0.6.9 must read the signed JSON before they
    # can update themselves. Check the real site and release bundle pre-sign.
    if ($bundle.Length -gt 2097152) { throw "client.json exceeds the legacy Windows installer limit." }
    $model = $bundle | ConvertFrom-Json
    $version = [string]$model.version
    if ($model.url -cne $Url -or $version -cnotmatch '^\d+\.\d+\.\d+$') { throw "Unexpected bundle origin/version." }

    # Test builds start with a signed older fixture. They cannot operate on
    # real profiles, register startup shortcuts or use production signing keys.
    $compilerOptions = @("/nologo","/optimize+","/target:winexe","/platform:anycpu","/utf8output","/codepage:65001",
        "/reference:System.IO.Compression.dll","/reference:System.IO.Compression.FileSystem.dll",
        "/reference:System.Windows.Forms.dll","/reference:System.Drawing.dll","/reference:System.Web.Extensions.dll",
        "/reference:System.Security.dll","/reference:Microsoft.CSharp.dll")
    function Write-CoLibManifest([string]$VersionText,[string]$ZipName,[string]$JsonName,[string]$SetupHash) {
        $hash = Get-CoLibFileHash $ZipName
        $canonical = @("CoLib-release-v1",$Url,$VersionText,$hash,$SetupHash) -join [char]10
        $signature = $rsa.SignData($utf8.GetBytes($canonical),"SHA256")
        $meta = [ordered]@{url=$Url;version=$VersionText;sha256=$hash;setup_sha256=$SetupHash;signature=[Convert]::ToBase64String($signature)}
        [IO.File]::WriteAllText((Join-Path $work $JsonName),($meta | ConvertTo-Json -Compress),$utf8)
    }
    if ($lab) {
        $old = "0.5.99"
        $prior = $bundle.Replace(('"version": "'+$version+'"'),('"version": "'+$old+'"'))
        if (($prior | ConvertFrom-Json).version -ne $old) { throw "Cannot prepare baseline." }
        $priorScript = $ps.Replace((Get-CoLibHash $utf8.GetBytes($bundle)),(Get-CoLibHash $utf8.GetBytes($prior)))
        $zip = [IO.Compression.ZipFile]::Open("$work\baseline.zip","Create")
        try {
            foreach ($entry in @(@("client.json",$prior),@("install.ps1",([char]0xFEFF+$priorScript)))) {
                $stream = $zip.CreateEntry($entry[0]).Open()
                try { $data = $utf8.GetBytes($entry[1]); $stream.Write($data,0,$data.Length) } finally { $stream.Dispose() }
            }
        } finally { $zip.Dispose() }
        Write-CoLibManifest $old "baseline.zip" "baseline.json" ("0"*64)
        $compilerOptions += @("/define:SIMULATION","/resource:$work\baseline.zip,baseline.zip","/resource:$work\baseline.json,baseline.json")
    }
    $homeText = [Convert]::ToBase64String($utf8.GetBytes([string]$LabHome))
    $generated = 'internal static class Site { public const string Origin="'+$Url+'"; public const string PublicKey="'+$pub+'"; public const string LabHome="'+$homeText+'"; }'
    [IO.File]::WriteAllText("$work\Site.cs",$generated,$utf8)
    $sources = @(Get-ChildItem -LiteralPath "$PSScriptRoot\..\src\client\windows" -Filter "*.cs" -File | ForEach-Object { $_.FullName })
    if ($lab) { $sources += "$PSScriptRoot\..\web\tests\InstallerExercise.cs" }
    $compiler = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
    & $compiler @compilerOptions "/out:$work\CoLib-Setup.exe" "$work\Site.cs" @sources
    if ($LASTEXITCODE -ne 0) { throw "Windows installer compilation failed." }
    if ($lab) {
        # A second build with the same disposable key exercises replacement
        # of a running launcher. It stays outside the lab's download folder.
        & $compiler @compilerOptions "/out:$work\previous.exe" "$work\Site.cs" @sources
        if ($LASTEXITCODE -ne 0) { throw "Simulation launcher compilation failed." }
        [IO.File]::Copy("$work\previous.exe",(Join-Path $LabHome "previous.exe"),$false)
    }
    $setupHash = Get-CoLibFileHash "CoLib-Setup.exe"
    # Bind the launcher to the script verified by legacy Windows versions.
    # The cross-platform ZIP remains independent of the signing computer.
    if (!$ps.Contains("__SIGNED_SETUP_SHA256__")) { throw "Missing updater pin." }
    $zip = [IO.Compression.ZipFile]::Open("$work\client.zip","Update")
    try {
        $zip.GetEntry("install.ps1").Delete()
        $stream = $zip.CreateEntry("install.ps1").Open()
        try {
            $data = $utf8.GetBytes(([char]0xFEFF+$ps.Replace("__SIGNED_SETUP_SHA256__",$setupHash)))
            $stream.Write($data,0,$data.Length)
        } finally { $stream.Dispose() }
    } finally { $zip.Dispose() }
    Write-CoLibManifest $version "client.zip" "release.json" $setupHash
    foreach ($item in @("client.zip","CoLib-Setup.exe","release.json")) {
        [IO.File]::Copy((Join-Path $work $item),(Join-Path $dest $item),$true)
    }
    Write-Host "Built client $version for $Url, lab=$lab. Publisher fingerprint $(Get-CoLibHash $utf8.GetBytes($pub))"
} finally {
    $rsa.Dispose()
    $sha.Dispose()
    if ([IO.Path]::GetDirectoryName($work) -eq $dest -and [IO.Path]::GetFileName($work) -match '^\.build-[0-9a-f]{32}$') {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
