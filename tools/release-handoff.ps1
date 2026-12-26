# tools/release-handoff.ps1
# Publish one accepted file pair to the shared staging inbox. No network API calls.
#Requires -Version 7.3
[CmdletBinding(DefaultParameterSetName='Digest')]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$ExpectedCommit,
    [Parameter(Mandatory)][string]$HandoffDirectory,
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory,ParameterSetName='Digest')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$AcceptedSha256,
    [Parameter(Mandatory,ParameterSetName='Report')][string]$ValidationReport
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'build-cache.ps1')
$expected = & (Join-Path $PSScriptRoot 'verify-release-assets.ps1') -Tag $Tag -ListExpectedAssets
if ((git -C $root rev-parse --verify HEAD) -cne $ExpectedCommit -or
    (git -C $root rev-parse --verify "refs/tags/$Tag^{commit}") -cne $ExpectedCommit) {
    throw 'Handoff requires the frozen release checkout.'
}
$source = [IO.Path]::GetFullPath($Archive,$root)
$basename = [IO.Path]::GetFileName($source)
$name = $basename
if ($basename -ceq 'AudioLibExplorer-latest-win-x64-portable.zip') {
    $name = "AudioLibExplorer-$Tag-win-x64-portable.zip"
}
if ($name -cnotin $expected -or "$name.sha256" -cnotin $expected) { throw "Archive outside release scope: $name" }
if ($ValidationReport) {
    $reportPath = [IO.Path]::GetFullPath($ValidationReport,$root)
    Assert-AudioLibUnlinkedPath $reportPath
    $report = Get-Content -Raw -LiteralPath $reportPath | ConvertFrom-Json
    if ($report.success -isnot [bool] -or !$report.success -or $report.tag -cne $Tag -or
        $report.commit -cne $ExpectedCommit -or $report.archive_sha256 -notmatch '\A[a-f0-9]{64}\z') {
        throw "Acceptance identity mismatch for $name."
    }
    $AcceptedSha256 = $report.archive_sha256
}
Assert-AudioLibUnlinkedPath $source
Assert-AudioLibUnlinkedPath "$source.sha256"
$line = [IO.File]::ReadAllText("$source.sha256").TrimEnd()
if ($line -cnotmatch '\A([a-fA-F0-9]{64})[ \t]+\*?([^\r\n]+)\z' -or $Matches[2] -cne $basename) {
    throw "Invalid source checksum for $name."
}
$hash = $Matches[1].ToLowerInvariant()
if ($hash -ine $AcceptedSha256) { throw "Accepted SHA256 mismatch for $name." }
$inbox = [IO.Path]::GetFullPath($HandoffDirectory,$root)
$assets = Join-Path $inbox 'assets'
$ready = Join-Path $inbox 'ready'
foreach ($directory in $assets,$ready) {
    Assert-AudioLibUnlinkedPath $directory
    $null = [IO.Directory]::CreateDirectory($directory)
}
$destination = Join-Path $assets $name
$receipt = Join-Path $ready "$name.ready.json"
$lockPath = Join-Path $ready "$name.lock"
foreach ($path in $destination,"$destination.sha256",$receipt,$lockPath) { Assert-AudioLibUnlinkedPath $path }
$lease = [IO.File]::Open($lockPath,'OpenOrCreate','ReadWrite','None')
try {
    # Never overwrite a visible asset, even after a failed or repeated handoff.
    $attempt = [guid]::NewGuid().ToString('N')
    $checksum = "$hash  $name" + [char]10
    if ([IO.File]::Exists($receipt)) {
        $prior = Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
        if ($prior.tag -cne $Tag -or $prior.commit -cne $ExpectedCommit -or $prior.archive -cne $name -or
            $prior.sha256 -cne $hash -or ![IO.File]::Exists($destination) -or ![IO.File]::Exists("$destination.sha256")) {
            throw "Conflicting or incomplete handoff for $name."
        }
    }
    if ([IO.File]::Exists($destination)) {
        if ((Get-FileHash -LiteralPath $destination).Hash -ine $hash -or
            (Get-FileHash -LiteralPath $source).Hash -ine $hash) { throw "Conflicting archive for $name." }
    } else {
        $temp = "$destination.$attempt.tmp"
        try {
            [IO.File]::Copy($source,$temp,$false)
            if ((Get-FileHash -LiteralPath $temp).Hash -ine $hash) { throw "Copied archive hash mismatch for $name." }
            [IO.File]::Move($temp,$destination)
        } finally {
            if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
        }
    }
    if ([IO.File]::Exists("$destination.sha256")) {
        if ([IO.File]::ReadAllText("$destination.sha256") -cne $checksum) { throw "Conflicting checksum for $name." }
    } else {
        [IO.File]::WriteAllText("$destination.sha256.$attempt.tmp",$checksum)
        [IO.File]::Move("$destination.sha256.$attempt.tmp","$destination.sha256")
    }
    if (![IO.File]::Exists($receipt)) {
        $record = [ordered]@{tag=$Tag;commit=$ExpectedCommit;archive=$name;sha256=$hash;ready_utc=[DateTime]::UtcNow.ToString('o')}
        [IO.File]::WriteAllText("$receipt.$attempt.tmp",($record | ConvertTo-Json -Compress))
        [IO.File]::Move("$receipt.$attempt.tmp",$receipt)
    }
} finally { $lease.Dispose() }
