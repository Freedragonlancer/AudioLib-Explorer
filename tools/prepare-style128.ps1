# tools/prepare-style128.ps1
# Prepare a client-only Style 128 directory. No downloads or persistent environment changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Model,
    [Parameter(Mandatory)][string]$RuntimeLibrary,
    [Parameter(Mandatory)][string]$Destination,
    [string]$CudaDirectory,
    [string]$CudnnDirectory
)
$ErrorActionPreference = 'Stop'
$expected = if ($env:AUDIOLIB_STYLE_LEGACY -eq '1') {
    '8f19042b7c70d6cb6e3e758108288a1611f859911f2b56cb6b438056a4981c09'
} else {
    '7906cf29227ad18b7a67e834021ae96fb240cba81845fab6d2e4fd36c8961086'
}
$source = Get-Item -LiteralPath $Model
if ($source.PSIsContainer -or $source.Length -ne 58365325 -or (Get-FileHash -LiteralPath $source.FullName -Algorithm SHA256).Hash -ne $expected) {
    throw 'Expected the canonical AudioLib Style 128 model. Check model SHA256.'
}
$library = Get-Item -LiteralPath $RuntimeLibrary
if ($library.PSIsContainer) { throw 'Specify the ONNX Runtime shared library file.' }
$config = [ordered]@{ library = $library.FullName }
foreach ($entry in @{ cuda = $CudaDirectory; cudnn = $CudnnDirectory }.GetEnumerator()) {
    if ($entry.Value) {
        $directory = Get-Item -LiteralPath $entry.Value
        if (!$directory.PSIsContainer) { throw "Expected a directory for $($entry.Key)." }
        $config[$entry.Key] = $directory.FullName
    }
}
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $target) { throw 'Choose a new directory to preserve existing client files.' }
[void][IO.Directory]::CreateDirectory($target)
$output = Join-Path $target 'style128.onnx'
[IO.File]::Copy($source.FullName, $output, $false)
if ((Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash -ne $expected) { throw 'Model copy verification failed.' }
$settings = Join-Path $target 'runtime.json'
$stream = [IO.File]::Open($settings, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
try {
    $data = [Text.Encoding]::UTF8.GetBytes(($config | ConvertTo-Json))
    $stream.Write($data, 0, $data.Length)
} finally {
    $stream.Dispose()
}
[pscustomobject]@{ Directory = $target; SHA256 = $expected; Runtime = $config.library }
