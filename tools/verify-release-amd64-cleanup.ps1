# tools/verify-release-amd64-cleanup.ps1
# Check the private cache-maintenance proof before publishing an AMD64 Docker payload.
#Requires -Version 7.3
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Receipt,
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$Commit,
    [Parameter(Mandatory,ParameterSetName='Create')][string]$NativeArchive,
    [Parameter(Mandatory,ParameterSetName='Resume')][ValidatePattern('\A[0-9a-f]{64}\z')][string]$NativeArchiveSha256
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'build-cache.ps1')

Assert-AudioLibUnlinkedPath $Receipt
$receiptFile = Get-Item -LiteralPath $Receipt -Force
if ($receiptFile.PSIsContainer -or $receiptFile.Length -gt 65536) {
    throw 'Invalid AMD64 cleanup receipt file.'
}
$proof = Get-Content -LiteralPath $receiptFile.FullName -Raw | ConvertFrom-Json -AsHashtable
if ($proof -isnot [Collections.IDictionary] -or $proof.schema_version -isnot [long] -or $proof.schema_version -ne 1 -or $proof.status -cne 'passed' -or
    $proof.tag -cne $Tag -or $proof.commit -cne $Commit -or $proof.archive_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
    $proof.cleanup_stage_status -cnotin @('passed', 'reused') -or $proof.budget_met -isnot [bool] -or !$proof.budget_met) {
    throw 'AMD64 cleanup receipt must report passed maintenance for the frozen release and native archive.'
}
$budget = $proof.cache_budget_gib
$remaining = $proof.cache_remaining_bytes
if (($budget -isnot [long] -and $budget -isnot [double]) -or ![double]::IsFinite($budget) -or
    $budget -le 0 -or $budget -gt 100000 -or $remaining -isnot [long] -or
    $remaining -lt 0 -or $remaining -gt [long]($budget * 1GB)) {
    throw 'AMD64 cleanup receipt exceeds the recorded cache budget or has invalid counts.'
}
if ($PSCmdlet.ParameterSetName -eq 'Create') {
    Assert-AudioLibUnlinkedPath $NativeArchive
    $archive = Get-Item -LiteralPath $NativeArchive -Force
    if ($archive.PSIsContainer -or $archive.Name -cne "AudioLibServer-$Tag-linux-x64.tar.gz") {
        throw 'Invalid AMD64 native archive for the requested release.'
    }
    $NativeArchiveSha256 = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash
}
if ($proof.archive_sha256 -isnot [string] -or $NativeArchiveSha256 -ine $proof.archive_sha256) {
    throw 'AMD64 cleanup receipt native archive SHA256 does not match the release payload.'
}
