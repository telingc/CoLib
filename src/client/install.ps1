# Windows PowerShell 5.1+ and PowerShell 7. No elevation or external modules.
[CmdletBinding()]
param(
  [ValidateSet("Auto","Codex","Antigravity","Both")][string]$Client = "Auto",
  [ValidateSet("Auto","Plugin","Skill")][string]$CodexMode = "Auto",
  [string]$Credentials,
  [string]$HomeDir,
  [switch]$UpdateOnly,
  [switch]$Offline,
  [switch]$CheckOnly
)
$ErrorActionPreference = "Stop"
$utf8 = New-Object Text.UTF8Encoding($false)
$customHome = -not [string]::IsNullOrWhiteSpace($HomeDir)
if (!$customHome) { $HomeDir = $HOME }
$HomeDir = [IO.Path]::GetFullPath($HomeDir)
$state = Join-Path $HomeDir ".colib"
$codexRoot = if (!$customHome -and $env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $HomeDir ".codex" }
$gemini = Join-Path $HomeDir ".gemini"
$archive = Join-Path $state ("backups/" + (Get-Date -Format "yyyyMMdd-HHmmss-fff"))
$changes = [Collections.Specialized.OrderedDictionary]::new()
$privateFile = Join-Path $state "credentials.json"
$bundlePath = Join-Path $PSScriptRoot "client.json"

function Read-CoLibJson([string]$Path) {
  try { return ([IO.File]::ReadAllText($Path) | ConvertFrom-Json) }
  catch { throw "无法解析 JSON 文件 $Path。请检查编码与格式。" }
}
function Get-CoLibDigest([string]$Text) {
  $sha = [Security.Cryptography.SHA256]::Create()
  try { return [BitConverter]::ToString($sha.ComputeHash($utf8.GetBytes($Text))).Replace("-","").ToLowerInvariant() }
  finally { $sha.Dispose() }
}
# The v0.6.7 launcher verifies and extracts only client.json and install.ps1.
# Only the publisher-signed Windows ZIP pins the companion executable. Plain
# ZIP installs, custom profiles and setup previews never enroll an updater.
function Update-CoLibLauncher {
  $expected = "__SIGNED_SETUP_SHA256__"
  if (!$UpdateOnly -or $expected -cnotmatch '^[0-9a-f]{64}$') { return }
  $updater = Join-Path $state "updater"
  $installedExe = Join-Path $updater "CoLib-Setup.exe"
  if (![IO.File]::Exists($installedExe) -or [IO.Path]::GetDirectoryName($PSScriptRoot) -ne $updater -or
      [IO.Path]::GetFileName($PSScriptRoot) -notmatch '^install-[0-9a-f]{32}$') { return }
  if ($customHome -and (!([uri]$url).IsLoopback -or ![IO.File]::Exists((Join-Path $HomeDir ".colib-simulation")))) { return }
  foreach ($item in @($updater, $installedExe)) {
    if ([IO.File]::GetAttributes($item) -band [IO.FileAttributes]::ReparsePoint) { throw "更新目录不能使用链接。" }
  }
  if ((Get-FileHash -Algorithm SHA256 -LiteralPath $installedExe).Hash -eq $expected) { return }
  $request = [Net.HttpWebRequest]::Create("$url/install/CoLib-Setup.exe")
  $request.AllowAutoRedirect = $false
  $request.Timeout = 15000
  $request.ReadWriteTimeout = 15000
  $response = $request.GetResponse()
  $buffer = [IO.MemoryStream]::new()
  try {
    if ([int]$response.StatusCode -ne 200) { throw "无法确认更新来源。" }
    $source = $response.GetResponseStream()
    $chunk = [byte[]]::new(16384)
    while (($n=$source.Read($chunk,0,$chunk.Length)) -gt 0) {
      if ($buffer.Length + $n -gt 4194304) { throw "更新器大小超限。" }
      $buffer.Write($chunk,0,$n)
    }
    $bytes = $buffer.ToArray()
  } finally { $buffer.Dispose(); $response.Dispose() }
  $sha=[Security.Cryptography.SHA256]::Create()
  try { $actual=[BitConverter]::ToString($sha.ComputeHash($bytes)).Replace("-","").ToLowerInvariant() }
  finally { $sha.Dispose() }
  if ($actual -cne $expected) { throw "更新器摘要与已验签的组件包不一致。" }
  # The launcher still holds install.lock. Rename the running image on its
  # own volume before installing the new one at the same Startup target.
  $next = Join-Path $updater ("next-"+[guid]::NewGuid().ToString("N")+".exe")
  $previous = Join-Path $archive "CoLib-Setup.exe"
  [IO.Directory]::CreateDirectory($archive) | Out-Null
  $stream=[IO.File]::Open($next,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
  try {
    try { $stream.Write($bytes,0,$bytes.Length); $stream.Flush($true) }
    finally { $stream.Dispose() }
    [IO.File]::Move($installedExe,$previous)
    try { [IO.File]::Move($next,$installedExe) }
    catch { [IO.File]::Move($previous,$installedExe); throw }
  } finally { if ([IO.File]::Exists($next)) { [IO.File]::Delete($next) } }
  # Read the original opt-in, never enable a disabled account. Failure to
  # register a timer does not invalidate the installed package or login link.
  try {
    $process = Start-Process -FilePath $installedExe -ArgumentList "--sync-schedule" -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -ne 0) { Write-Warning "系统未开放定时更新，保留登录检查。" }
  } catch { Write-Warning "下次登录时重试定时设置。" }
}
function Invoke-CoLibJoin([switch]$Activate) {
  $payload = @{invite=$code}
  if ($Activate) { $payload.token_hash = Get-CoLibDigest $token }
  try {
    $reply = Invoke-RestMethod -Uri "$url/api/join" -Method Post -ContentType "application/json" -Body ($payload | ConvertTo-Json -Compress) -MaximumRedirection 0 -TimeoutSec 12
    if ($reply.member_id -cne $member -or $reply.activated -ne [bool]$Activate) { throw "receipt" }
  } catch {
    if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 410) {
      throw "邀请已过期、失效或已使用。请打开新的邀请链接。"
    }
    throw "无法确认邀请，请检查网络并在本机重新运行安装器。"
  }
}
function Test-CoLibConnection {
  try {
    $headers = @{Authorization="Bearer $token"}
    $info = Invoke-RestMethod -Method Post -Uri "$url/mcp" -Headers $headers -MaximumRedirection 0 -TimeoutSec 10 -ContentType "application/json" -Body '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
    if ($info.result.tools.name -notcontains "dashboard") { throw "server" }
    if ($info.result.tools.name -notcontains "app_bounty") { Write-Warning "服务器尚未启用多人接榜，请管理员升级服务端。" }
    Write-Host "已验证 CoLib 服务和成员连接。"
  } catch { throw "无法验证 $url 的成员连接。请检查网络和凭据。" }
}
function Write-CoLibFile([string]$Root, [string]$Relative, [string]$Content, [string]$Scope) {
  if ($Relative -notmatch '^[a-zA-Z0-9_./-]+$' -or $Relative -match '(^/|(^|/)\.\.(/|$))') { throw "无效的安装路径。" }
  $file = Join-Path $Root $Relative
  if ([IO.File]::Exists($file) -and [IO.File]::ReadAllText($file) -ceq $Content) { return }
  $old = $null
  if ([IO.File]::Exists($file)) {
    $old = Join-Path $archive "$Scope/$Relative"
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($old)) | Out-Null
  }
  [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file)) | Out-Null
  # Keep a short sibling name. Windows PowerShell 5 may still enforce
  # MAX_PATH when the user profile or plugin directory is nested deeply.
  $tmp = [IO.Path]::Combine([IO.Path]::GetDirectoryName($file),[IO.Path]::GetRandomFileName())
  try {
    [IO.File]::WriteAllText($tmp,$Content,$utf8)
    if ($old) { [IO.File]::Replace($tmp,$file,$old) }
    else { [IO.File]::Move($tmp,$file) }
    $changes.Add($file, $old)
  } finally { if ([IO.File]::Exists($tmp)) { [IO.File]::Delete($tmp) } }
}
function Get-CoLibToml([string]$Current, [bool]$Paired = $false) {
  # Match only real table headings. Ignore examples inside multi-line strings.
  $strings = @'
(?s)"{3}.*?(?<!\\)"{3,5}|'{3}.*?'{3,5}|"(?:\\.|[^"\\\n])*"|'[^'\n]*'|#[^\n]*
'@
  $visible = [regex]::Replace($Current, $strings, [Text.RegularExpressions.MatchEvaluator]{
    param($part)
    if ($part.Value.Contains([char]10)) { return $part.Value -replace '[^\r\n]',' ' }
    return $part.Value
  })
  if ($visible -cmatch '(?m)^[ \t]*mcp_servers\s*(?:=|\.\s*["'']?colib["'']?\s*[.=])' -or $visible -cmatch '(?ms)^\s*\[mcp_servers\][^\[]*?^\s*["'']?colib["'']?\s*=') {
    throw "检测到内联 CoLib 表，不能安全更新连接。原配置保持不变。"
  }
  $table = '^\s*\[\s*["'']?mcp_servers["'']?\s*\.\s*["'']?colib["'']?(\s*\.\s*["'']?http_headers["'']?)?\s*\]\s*(?:#[^\n]*)?$'
  $eol = if ($Current.Contains(([string][char]13+[char]10))) { [Environment]::NewLine } else { [string][char]10 }
  $endpoint = 'url = "' + $url + '/mcp"'
  $auth = @(('Authorization = "Bearer ' + $token + '"'), 'X-CoLib-Client = "Codex"', 'X-CoLib-Platform = "Windows"', ('X-CoLib-Version = "' + $bundle.version + '"')) -join $eol
  if ($Paired) { $auth += $eol + 'X-CoLib-Board = "local"' }
  $output = New-Object Text.StringBuilder
  $lines = [regex]::Split($Current,"(?<=\n)")
  $code = [regex]::Split($visible,"(?<=\n)")
  $section = ""
  $seen = @{}
  for ($i=0; $i -lt $lines.Length; ++$i) {
    $line = $lines[$i]
    $active = $code[$i]
    if ($active -match '^\s*\[') {
      $section = ""
      if ($active -cmatch $table) {
        $section = if ($Matches[1]) { "headers" } else { "server" }
        if ($seen[$section]) { throw "检测到重复的 CoLib 表，请先确认保留哪一个。" }
        $seen[$section] = $true
        $value = if ($section -eq "headers") { $auth } else { $endpoint }
        [void]$output.Append($line.TrimEnd([char]13,[char]10)).Append($eol).Append($value).Append($eol)
        continue
      }
    }
    if ($section -eq "server") {
      if ($active -cmatch '^\s*["'']?(?:url|bearer_token_env_var)["'']?\s*=') { continue }
      if ($active -cmatch '^\s*["'']?(?:command|args|http_headers|env_http_headers)["'']?\s*[.=]') {
        throw "检测到自定义 CoLib 传输配置，未覆盖原来的连接。"
      }
    }
    if ($section -eq "headers" -and $active -match '^\s*["'']?(?:Authorization|X-CoLib-Client|X-CoLib-Version|X-CoLib-Platform|X-CoLib-Board)["'']?\s*=') { continue }
    [void]$output.Append($line)
  }
  $result = $output.ToString()
  if (!$seen.server) {
    if ($result.Trim().Length) { $result = $result.TrimEnd() + $eol + $eol }
    $result += @('[mcp_servers.colib]', $endpoint,'startup_timeout_sec = 10','tool_timeout_sec = 30','') -join $eol
  }
  if (!$seen.headers) { $result = $result.TrimEnd() + $eol + '[mcp_servers.colib.http_headers]' + $eol + $auth + $eol }
  return $result
}
function Install-CoLibSkill([string]$Root, [string]$Scope) {
  foreach ($item in $bundle.skill.PSObject.Properties) {
    $content = ([string]$item.Value).Replace("{{member_id}}",$member)
    Write-CoLibFile $Root ("skills/colib-librarian/" + $item.Name) $content $Scope
  }
}
function Get-CoLibWorkbench([string]$Root) {
  # Bind the interpreter path now. Never resolve a script relative to the vault.
  $python = Get-Command python.exe -CommandType Application -All -ErrorAction SilentlyContinue |
    Where-Object { $_.Source -notmatch '\\WindowsApps\\' } | Select-Object -First 1
  if (!$python) { return $null }
  $path = Join-Path $Root 'skills/colib-librarian/scripts/workbench.py'
  return [ordered]@{command=$python.Source;args=@('-I','-B',$path,'stdio','--board','--state-dir',$state)}
}
function Invoke-CoLibPlugin([string[]]$Arguments) {
  $env:CODEX_HOME = $codexRoot
  if ($customHome) { $env:USERPROFILE = $HomeDir; $env:HOME = $HomeDir }
  Push-Location -LiteralPath $state
  try { $result = & $cli @Arguments 2>$null }
  finally { Pop-Location }
  if ($LASTEXITCODE -ne 0) { throw "Codex 未能安装本地插件。可使用 -CodexMode Skill 安装独立 Skill。" }
  return ($result -join " " | ConvertFrom-Json)
}
try {
  if ((Get-FileHash -LiteralPath $bundlePath -Algorithm SHA256).Hash -ne "__BUNDLE_HASH__") {
    throw "安装包内容不完整或版本混用，请重新解压。"
  }
  $bundle = Read-CoLibJson $bundlePath
  if ($bundle.format -ne 1) { throw "不支持此版本的安装包。" }
  $near = Join-Path $PSScriptRoot "credentials.json"
  if (!$Credentials -and [IO.File]::Exists($privateFile)) { $Credentials = $privateFile }
  if (!$Credentials -and [IO.File]::Exists($near)) { $Credentials = $near }
  $code = $null
  $invitationFile = Join-Path $PSScriptRoot "invitation.txt"
  $invitation = if ([IO.File]::Exists($invitationFile)) { [IO.File]::ReadAllText($invitationFile).Trim() } else { "" }
  $hadPrivate = [IO.File]::Exists($privateFile)
  if ($UpdateOnly) {
    if (!$hadPrivate -or $Credentials -ne $privateFile -or $invitation -or $Offline) { throw "自动更新需要本机已激活的在线账号。" }
    $installed = Read-CoLibJson (Join-Path $state "installation.json")
    if ([version]$installed.version -ge [version]$bundle.version) { Write-Host "本机已是最新版本。"; exit 0 }
    if (!$installed.client) { throw "缺少安装目标，请运行一次新版安装程序。" }
    $Client = $installed.client
    if ($installed.codex_mode) { $CodexMode = $installed.codex_mode }
  }
  if ($Credentials) {
    $creds = Read-CoLibJson $Credentials
    $member = [string]$creds.member_id
    $url = ([string]$creds.url).TrimEnd("/")
    $token = [string]$creds.token
    if ($UpdateOnly -and ($url -cne $bundle.url -or $member -cne $installed.member_id)) { throw "安装来源或账号已变化，未自动更新。" }
    if ($invitation -and ($url -cne $bundle.url -or $invitation -cnotmatch ('^cl[jpd]_'+[regex]::Escape($member)+'_[0-9a-f]{48}$'))) {
      throw "本机已连接其他账号或小组。请使用通用更新包，原配置未改动。"
    }
    if ($invitation -and $hadPrivate -and $Credentials -ne $privateFile) { throw "私人邀请不能与其他凭据同时安装。" }
    if ($invitation -and $creds.joined_with -cne (Get-CoLibDigest $invitation)) { $Credentials = $null }
  }
  if (!$Credentials) {
    $url = $bundle.url
    Write-Host "首次接入 $url"
    if (!$invitation) {
      $secret = Read-Host "粘贴私人邀请链接或已有 Token（输入隐藏）" -AsSecureString
      $invitation = [Net.NetworkCredential]::new("",$secret).Password.Trim()
    }
    $prefix = "$url/join#"
    if ($invitation.StartsWith($prefix, [StringComparison]::Ordinal)) { $invitation = $invitation.Substring($prefix.Length) }
    if ($invitation -cmatch '^cl[jpd]_([a-z0-9_-]{1,32})_[0-9a-f]{48}$') {
      if ($Offline) { throw "首次激活邀请必须联网。" }
      $member = $Matches[1]
      $code = $invitation
      $pending = Join-Path $state ("join-"+(Get-CoLibDigest $code).Substring(0,24)+".json")
      $retry = [IO.File]::Exists($pending)
      if ($retry) {
        $staged = Read-CoLibJson $pending
        if ($staged.url -cne $url -or $staged.member_id -cne $member) { throw "待激活账号与本机不匹配。" }
        $token = [string]$staged.token
      }
      else {
        $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
        $bytes = New-Object byte[] 20
        try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
        $token = "clb_"+$member+"_"+[BitConverter]::ToString($bytes).Replace("-","").ToLowerInvariant()
      }
    } elseif ($invitation -cmatch '^clb_([a-z0-9_-]{1,32})_[0-9a-f]{40}$') {
      $member = $Matches[1]
      $token = $invitation
    } else { throw "请使用本组的完整邀请链接或本人 Token。" }
  }
  if ($member -cnotmatch '^[a-z0-9_-]{1,32}$' -or $token -cnotmatch ('^clb_'+[regex]::Escape($member)+'_[0-9a-f]{40}$')) {
    throw "成员标识与 Token 格式不匹配，请使用本人的 credentials.json。"
  }
  if ($url -notmatch '^https?://([a-z0-9_.-]+|\[[0-9a-f:]+\])(:\d{1,5})?(/[a-z0-9_./~-]*)?$' -or
      ($url -match '^http:' -and !([uri]$url).IsLoopback)) { throw "请使用 HTTPS 或环回地址。" }
  if (!$Offline -and !$code) { Test-CoLibConnection }
  $cli = (Get-Command codex -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
  $useCodex = $Client -in "Both","Codex" -or ($Client -eq "Auto" -and ($cli -or [IO.Directory]::Exists($codexRoot)))
  $useGemini = $Client -in "Both","Antigravity" -or ($Client -eq "Auto" -and [IO.Directory]::Exists($gemini))
  if (!$useCodex -and !$useGemini) { throw "未检测到客户端。请使用 -Client Codex 或 -Client Antigravity。" }
  $config = Join-Path $codexRoot "config.toml"
  $toml = if ([IO.File]::Exists($config)) { [IO.File]::ReadAllText($config) } else { "" }
  $skillPath = Join-Path $codexRoot "skills/colib-librarian/SKILL.md"
  $hadPlugin = $toml.Contains("colib@colib-team")
  if ($UpdateOnly) {
    # Never recreate a client the user removed or overwrite another account.
    if ($useCodex -and (!$toml.Contains("Bearer $token") -or ($CodexMode -eq "Plugin" -and !$hadPlugin) -or ($CodexMode -eq "Skill" -and ![IO.File]::Exists($skillPath)))) { $useCodex = $false }
    $geminiConfig = Join-Path $gemini "config/plugins/colib/mcp_config.json"
    if ($useGemini -and (![IO.File]::Exists($geminiConfig) -or (Read-CoLibJson $geminiConfig).mcpServers.colib.headers.Authorization -cne "Bearer $token")) { $useGemini = $false }
    if (!$useCodex -and !$useGemini) { throw "未找到仍在使用的 CoLib 连接，已跳过更新。" }
  }
  if ($useCodex) {
    if ($CodexMode -eq "Auto") {
      $CodexMode = if ($hadPlugin -or ($cli -and ![IO.File]::Exists($skillPath))) { "Plugin" } else { "Skill" }
    }
    if ($CodexMode -eq "Plugin" -and (!$cli -or [IO.File]::Exists($skillPath))) { throw "未找到 Codex CLI 或已有独立 Skill。请使用 -CodexMode Skill 避免重复安装。" }
    if ($CodexMode -eq "Skill" -and $hadPlugin) { throw "已安装 Codex 插件，请使用插件模式更新。" }
    $skillBase = if ($CodexMode -eq "Skill") { $codexRoot } else { Join-Path $state "marketplace/plugins/colib" }
    $localSpec = Get-CoLibWorkbench $skillBase
    $paired = $false
    if ($localSpec) {
      $eol = if ($toml.Contains(([string][char]13+[char]10))) { [Environment]::NewLine } else { [string][char]10 }
      $block = @(
        '[mcp_servers.colib_local]', ('command = ' + (ConvertTo-Json $localSpec.command -Compress)),
        ('args = ' + (ConvertTo-Json $localSpec.args -Compress)), 'tool_timeout_sec = 100'
      ) -join $eol
      $oldBlock = $block.Replace('"--board",', '')
      if ($toml -match '(?ms)^\s*\[\s*mcp_servers\s*\.\s*["'']?colib(?:_local)?["'']?\s*\][^\[]*?(?:(?:disabled|enabled)_tools\s*=|enabled\s*=\s*false)') {
        $toml = $toml.Replace($block, $oldBlock)
      } elseif (!$toml.Contains("colib_local")) {
        $toml = $toml.TrimEnd() + $eol + $eol + $block + $eol
        $paired = $true
      } elseif ($toml.Contains($oldBlock) -or $toml.Contains($block)) {
        # Only upgrade the exact local arguments installed by CoLib.
        $toml = $toml.Replace($oldBlock, $block)
        $paired = $true
      }
    }
    $merged = Get-CoLibToml $toml $paired
  }
  Write-Host "CoLib $($bundle.version)  @$member  $url"
  if ($useCodex) { Write-Host "Codex · $CodexMode" }
  if ($useGemini) { Write-Host "Antigravity · Plugin" }
  if ($CheckOnly) {
    if ($code) { Invoke-CoLibJoin; Write-Host "邀请有效，尚未激活。" }
    Write-Host "检查完成，未写入文件。"
    exit 0
  }
  if ($code) {
    # Keep the credential independent from the plugin rollback. Retrying
    # after a lost HTTP reply verifies the staged secret on this machine.
    if (!$retry) {
      Invoke-CoLibJoin
      [IO.Directory]::CreateDirectory($state) | Out-Null
      $body = [ordered]@{member_id=$member;url=$url;token=$token;joined_with=(Get-CoLibDigest $code)} | ConvertTo-Json
      $stream = [IO.File]::Open($pending, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
      try { $raw = $utf8.GetBytes($body); $stream.Write($raw, 0, $raw.Length) }
      finally { $stream.Dispose() }
    }
    $verified = $false
    try { Invoke-CoLibJoin -Activate }
    catch {
      if (!$retry) { throw }
      Test-CoLibConnection
      $verified = $true
    }
    if ($hadPrivate) {
      if ((Read-CoLibJson $privateFile).token -cne $creds.token) { throw "账号在安装期间发生变化，已保留待恢复凭据。" }
      [IO.Directory]::CreateDirectory($archive) | Out-Null
      [IO.File]::Replace($pending,$privateFile,(Join-Path $archive "previous-credentials.json"))
    } else { [IO.File]::Move($pending,$privateFile) }
    $Credentials = $privateFile
    Write-Host "已激活本机账号。若后续插件安装中断，直接重试即可。"
    if (!$verified) { Test-CoLibConnection }
  }
  if (!$Credentials -or ![IO.File]::Exists($privateFile) -or ($Credentials -ne $privateFile -and ((Read-CoLibJson $privateFile).token -cne $token -or (Read-CoLibJson $privateFile).url -cne $url))) {
    Write-CoLibFile $state "credentials.json" ([ordered]@{member_id=$member;url=$url;token=$token} | ConvertTo-Json) "state"
  }
  if ($useGemini) {
    $plugin = Join-Path $gemini "config/plugins/colib"
    Write-CoLibFile $plugin "plugin.json" ($bundle.antigravity | ConvertTo-Json -Depth 10) "antigravity"
    Write-CoLibFile $plugin "assets/logo.svg" $bundle.logo "antigravity"
    Write-CoLibFile $plugin "rules/AGENTS.md" $bundle.skill.'references/constitution.md' "antigravity"
    $mcp = [ordered]@{mcpServers=[ordered]@{colib=[ordered]@{url="$url/mcp";headers=@{Authorization="Bearer $token";"X-CoLib-Client"="Antigravity";"X-CoLib-Platform"="Windows";"X-CoLib-Version"=$bundle.version}}}}
    $localSpec = Get-CoLibWorkbench $plugin
    if ($localSpec) {
      $mcp.mcpServers['colib_local'] = $localSpec
      $mcp.mcpServers.colib.headers['X-CoLib-Board'] = 'local'
    }
    Write-CoLibFile $plugin "mcp_config.json" ($mcp | ConvertTo-Json -Depth 10) "antigravity"
    Install-CoLibSkill $plugin "antigravity"
  }
  if ($useCodex) {
    Write-CoLibFile $codexRoot "config.toml" $merged "codex"
    if ($CodexMode -eq "Skill") { Install-CoLibSkill $codexRoot "codex" }
    else {
      $market = Join-Path $state "marketplace"
      $plugin = Join-Path $market "plugins/colib"
      Write-CoLibFile $market ".agents/plugins/marketplace.json" ($bundle.catalog | ConvertTo-Json -Depth 10) "catalog"
      Write-CoLibFile $plugin "plugin.json" ($bundle.codex | ConvertTo-Json -Depth 10) "plugin"
      Write-CoLibFile $plugin "assets/logo.svg" $bundle.logo "plugin"
      Install-CoLibSkill $plugin "plugin"
      $source = Invoke-CoLibPlugin @("plugin","marketplace","add","./marketplace","--json")
      if ($source.marketplaceName -ne "colib-team") { throw "本地插件目录未生效。" }
      $added = Invoke-CoLibPlugin @("plugin","add","colib@colib-team","--json")
      if ($added.pluginId -ne "colib@colib-team") { throw "未收到 Codex 插件安装回执。" }
    }
  }
  $target = if ($useCodex -and $useGemini) { "Both" } elseif ($useCodex) { "Codex" } else { "Antigravity" }
  Write-CoLibFile $state "installation.json" ([ordered]@{version=$bundle.version;bundle="__BUNDLE_HASH__";member_id=$member;client=$target;codex_mode=$CodexMode} | ConvertTo-Json) "state"
  Update-CoLibLauncher
  if ([IO.Directory]::Exists($archive)) { Write-Host "旧文件仅在本机备份至 $archive" }
  Write-Host "安装完成。重启已打开的客户端，在新对话中说「打开 CoLib 看板」。"
} catch {
  $why = $_.Exception.Message
  foreach ($file in $changes.Keys) {
    $old = $changes[$file]
    if ($old) { [IO.File]::Copy($old,$file,$true) }
    elseif ([IO.File]::Exists($file)) { [IO.File]::Delete($file) }
  }
  [Console]::Error.WriteLine("CoLib 安装未完成。$why")
  exit 1
}
