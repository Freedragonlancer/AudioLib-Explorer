# tools/beta-agent-skill.ps1
# Before compilation, run the tagged packager against the frozen Beta commit.
# After compilation, compare the unbound CLI export against that exact preview.
#Requires -Version 7.3
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$CandidateCommit,
    [Parameter(Mandatory)][string]$RunDirectory,
    [ValidateNotNullOrEmpty()][string]$CliPath
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'build-cache.ps1')
$root = Split-Path $PSScriptRoot -Parent
$parent = [IO.Path]::GetFullPath('.rust-validation/release-pipeline', $root)
$run = [IO.Path]::GetFullPath($RunDirectory, $root)
$comparison = if ($IsWindows) { [StringComparison]::OrdinalIgnoreCase } else { [StringComparison]::Ordinal }
if (!$run.StartsWith($parent + [IO.Path]::DirectorySeparatorChar, $comparison)) { throw 'Expected a private pipeline RunDirectory.' }
Assert-AudioLibUnlinkedPath $run
$null = [IO.Directory]::CreateDirectory($run)
$archive = Join-Path $run 'skill-preview.zip'
$preview = Join-Path $run 'skill-preview.json'
$report = Join-Path $run 'skill-export.json'
foreach ($path in $archive,$preview,$report) { Assert-AudioLibUnlinkedPath $path }
$packager = Join-Path $PSScriptRoot 'package-agent-skill.ps1'
function Get-Digest([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Get-ByteDigest([byte[]]$Bytes) { [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant() }

# Never leave an older PASS at the path for a failed attempt.
if (!$CliPath) { [IO.File]::Delete($preview) }
else { [IO.File]::Delete($report) }
if ($CandidateCommit -cne (& git -C $root rev-parse HEAD)) { throw 'Beta candidate must match HEAD.' }
$identity = [ordered]@{
    schema_version=1; tag=$Tag; commit=$CandidateCommit
    skill_tree=(& git -C $root rev-parse --verify "$($CandidateCommit):.agents/skills/audiolib-explorer")
    packager_sha256=(Get-Digest $packager)
}
$scratch = Join-Path $run ('skill-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $scratch
try {
    if (!$CliPath) {
        $built = & $packager -Tag $Tag -CandidateCommit $CandidateCommit -OutputDirectory $scratch | ConvertFrom-Json
        [IO.File]::Move($built.archive, $archive, $true)
        $identity.zip_sha256 = $built.sha256
        $identity.files = $built.files
        $destination = $preview
    } else {
        $proof = Get-Content -LiteralPath $preview -Raw | ConvertFrom-Json -AsHashtable
        foreach ($key in $identity.Keys) {
            if ($proof[$key] -cne $identity[$key]) { throw "Stale Skill preview: $key." }
        }
        if ($proof.status -cne 'passed' -or $proof.zip_sha256 -cne (Get-Digest $archive)) { throw 'Invalid Skill preview digest or status.' }
        $cli = [IO.Path]::GetFullPath($CliPath, $root)
        Assert-AudioLibUnlinkedPath $cli
        $identity.zip_sha256 = $proof.zip_sha256
        $identity.cli_sha256 = Get-Digest $cli
        $savedData = $env:AUDIOLIB_DATA_DIR
        Push-Location -LiteralPath $scratch
        try {
            $env:AUDIOLIB_DATA_DIR = Join-Path $scratch 'data'
            $reply = & $cli agent skill export --to skills | ConvertFrom-Json
            if ($LASTEXITCODE -ne 0 -or $reply.success -isnot [bool] -or !$reply.success -or $reply.api_version -ne 1 -or
                $reply.data.bound -isnot [bool] -or $reply.data.bound -or $reply.data.files -ne $proof.files) {
                throw 'Expected a successful unbound CLI Skill export.'
            }
        } finally {
            Pop-Location
            $env:AUDIOLIB_DATA_DIR = $savedData
        }
        $export = Join-Path $scratch 'skills'
        Assert-AudioLibUnlinkedPath $export
        $files = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
        foreach ($item in Get-ChildItem -LiteralPath $export -Recurse -Force) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked Skill export entry.' }
            if (!$item.PSIsContainer) {
                $name = [IO.Path]::GetRelativePath($export,$item.FullName).Replace([IO.Path]::DirectorySeparatorChar,[char]'/')
                $files.Add($name,$item.FullName)
            }
        }
        $utf8 = [Text.UTF8Encoding]::new($false,$true)
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $members = @(foreach ($entry in $zip.Entries) {
                if (!$entry.Name) { continue }
                $name = $entry.FullName
                if (!$files.ContainsKey($name)) { throw "Missing or misnamed Skill export: $name." }
                $bytes = [IO.File]::ReadAllBytes($files[$name])
                $null = $files.Remove($name)
                $stream = $entry.Open()
                $buffer = [IO.MemoryStream]::new()
                try { $stream.CopyTo($buffer); $original = $buffer.ToArray() }
                finally { $stream.Dispose(); $buffer.Dispose() }
                # Preserve BOM, Unicode form, spaces, bare CR and the final newline.
                $left = $utf8.GetString($original).Replace("`r`n","`n")
                $right = $utf8.GetString($bytes).Replace("`r`n","`n")
                if (![string]::Equals($left,$right,[StringComparison]::Ordinal)) { throw "Skill export differs: $name." }
                [ordered]@{path=$name; zip_sha256=(Get-ByteDigest $original); export_sha256=(Get-ByteDigest $bytes)}
            })
        } finally { $zip.Dispose() }
        if ($files.Count -or $members.Count -ne $proof.files) { throw 'Unexpected Skill export file set.' }
        if ($identity.cli_sha256 -cne (Get-Digest $cli) -or $identity.zip_sha256 -cne (Get-Digest $archive)) {
            throw 'Beta CLI or Skill preview changed during export.'
        }
        $identity.files = $members.Count
        $identity.members = $members
        $destination = $report
    }
    $identity.status = 'passed'
    $temp = Join-Path $scratch 'receipt.json'
    [IO.File]::WriteAllText($temp, ($identity | ConvertTo-Json -Depth 5))
    [IO.File]::Move($temp, $destination, $true)
    Write-Host "Verified $($identity.files) Skill files. Receipt: $destination"
} finally {
    Assert-AudioLibUnlinkedPath $scratch
    if ([IO.Path]::GetDirectoryName($scratch) -cne $run.TrimEnd([IO.Path]::DirectorySeparatorChar) -or
        [IO.Path]::GetFileName($scratch) -cnotmatch '^skill-[a-f0-9]{32}$') { throw 'Unsafe Skill cleanup path.' }
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
