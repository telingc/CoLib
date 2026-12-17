$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Join-Path $PSScriptRoot '..')

function Invoke-CoLibMember {
    param([string[]]$Arguments)
    if (Test-Path -LiteralPath 'target\release\colib.exe' -PathType Leaf) {
        & '.\target\release\colib.exe' member @Arguments
    } else {
        & cargo run --locked --offline -- member @Arguments
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

Write-Host '本机 CoLib 成员。线上团队请在管理员看板右下角选择「成员管理」。'
Invoke-CoLibMember -Arguments @('list')
Write-Host '1 邀请新成员   2 重新邀请现有成员   3 邀请恢复已停用的成员'
$choice = (Read-Host '选择操作，留空退出').Trim()
if ($choice -notin '1','2','3') { exit 0 }
$memberId = (Read-Host '成员 ID，留空退出').Trim()
if (!$memberId) { exit 0 }
if ($memberId -cnotmatch '^[a-z0-9_-]{1,32}$') {
    throw '请使用 1 至 32 位小写英文字母、数字、短横线或下划线。'
}
if ($choice -ne '1') {
    $commandArgs = @('reinvite')
    if ($choice -eq '3') { $commandArgs += '--restore' }
    Invoke-CoLibMember -Arguments ($commandArgs + @('--', $memberId))
    exit 0
}
$displayName = (Read-Host '显示名，可留空').Trim()
if ($displayName -match '[\p{Cc}"]' -or $displayName.Length -gt 64) {
    throw '显示名请使用 64 字以内的文字，避免控制字符或双引号。'
}
$commandArgs = @('invite')
if ($displayName) { $commandArgs += "--name=$displayName" }
Invoke-CoLibMember -Arguments ($commandArgs + @('--', $memberId))
