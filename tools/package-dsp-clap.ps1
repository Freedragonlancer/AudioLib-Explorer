# tools/package-dsp-clap.ps1
#Requires -Version 7.3
[CmdletBinding()]
param([string]$OutputDirectory='dist/dsp',[bool]$CleanBuildArtifacts=$true,[string]$Tag)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'build-cache.ps1')
. (Join-Path $PSScriptRoot 'dependency-licenses.ps1')
$triple = 'x86_64-pc-windows-msvc'
if (!$IsWindows) { throw 'This package requires Windows x64 MSVC.' }
$name = 'AudioLibDSP-win-x64.clap.zip'
if ($PSBoundParameters.ContainsKey('Tag')) {
    $name = "AudioLibDSP-$Tag-win-x64-clap.zip"
    $assets = & (Join-Path $PSScriptRoot 'verify-release-assets.ps1') -Tag $Tag -ListExpectedAssets
    if ($name -cnotin $assets) { throw 'This release does not ship the standalone CLAP plugin.' }
    $commit = git -C $root rev-parse --verify "refs/tags/$Tag^{commit}"
    if ($commit -cne (git -C $root rev-parse HEAD) -or (git -C $root status --porcelain)) {
        throw 'The CLAP package requires a clean checkout of the requested tag.'
    }
    & (Join-Path $PSScriptRoot 'check-release.ps1') -Tag $Tag | Out-Host
}
$destination = [IO.Path]::GetFullPath($OutputDirectory, $root)
$null = [IO.Directory]::CreateDirectory($destination)
$null = Assert-LicensePath $destination
$zip = Join-Path $destination $name
$payload = Join-Path $destination 'AudioLibDSP'
if ((Test-Path -LiteralPath $zip) -or (Test-Path -LiteralPath "$zip.sha256") -or (Test-Path -LiteralPath $payload)) { throw 'Select a fresh output directory.' }
$ctx = $null
$lease = $null
Push-Location $root
try {
    $lease = Enter-AudioLibBuildLease $root
    $ctx = Enter-AudioLibBuildEnvironment $root
    $graph = Get-AudioLibLicenseGraph -Root $root -Packages @('audiolib-clap') -Target $triple
    foreach ($notice in (Get-AudioLibNoticePlan -Graph $graph -Root $root)) {
        foreach ($file in $notice.files) { $null = Get-FileHash -LiteralPath $file.source -Algorithm SHA256 }
    }
    $diagnostics = if ($Tag) { Join-Path $root ".rust-validation/release-pipeline/$Tag/windows-clap/attempts/build-$([guid]::NewGuid().ToString('N'))" }
    Invoke-AudioLibReleaseCargo @('build','--release','--locked','--target',$triple,'-p','audiolib-clap') $ctx.TargetDirectory $diagnostics
    $null = New-Item -ItemType Directory -Path $payload
    $bin = Join-Path $payload 'AudioLibDSP.clap'
    Copy-Item -LiteralPath (Join-Path $ctx.TargetDirectory "$triple/release/audiolib_dsp_clap.dll") -Destination $bin
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE'),(Join-Path $root 'doc/dsp/CLAP.md') -Destination $payload
    $null = Write-AudioLibLicenseBundle -Graph $graph -Root $root -PayloadRoot $payload -Artifacts @{'AudioLibDSP.clap'=$bin}
    $null = Test-AudioLibLicenseBundle -PayloadRoot $payload -ExpectedRoots @('audiolib-clap') -Target $triple -ExpectedArtifacts @('AudioLibDSP.clap')
    [IO.Compression.ZipFile]::CreateFromDirectory($payload,$zip)
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $digest = [IO.File]::Open("$zip.sha256",[IO.FileMode]::CreateNew)
    try { $digest.Write([Text.Encoding]::ASCII.GetBytes("$hash  $([IO.Path]::GetFileName($zip))`n")) } finally { $digest.Dispose() }
    [ordered]@{archive=$zip;sha256=$hash;plugin_sha256=(Get-FileHash -LiteralPath $bin).Hash} | ConvertTo-Json -Compress
} finally {
    Pop-Location
    if ($lease) { $lease.Dispose() }
    if ($ctx) { Exit-AudioLibBuildEnvironment $ctx }
}
if ($CleanBuildArtifacts) {
    if ($Tag) { Invoke-AudioLibPostBuildCleanup $root $ctx.TargetDirectory 12 -PreserveReleaseDependencies }
    else { Invoke-AudioLibPostBuildCleanup $root $ctx.TargetDirectory }
}
