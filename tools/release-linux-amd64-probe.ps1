# tools/release-linux-amd64-probe.ps1
# Exercise an empty, registered build target on the mounted AMD64 release volume.
function Invoke-AudioLibAmd64EmptyTargetProbe {
    $probeRoot = Join-Path $cache ('amd64-beta-probe-' + [guid]::NewGuid().ToString('N'))
    $probeTarget = Join-Path $probeRoot 'target'
    $project = Join-Path $probeRoot 'fixture'
    $manifest = Join-Path $project 'Cargo.toml'
    Assert-AudioLibUnlinkedPath $probeRoot
    $null = New-Item -ItemType Directory -Path $probeRoot
    $null = New-Item -ItemType Directory -Path (Join-Path $project 'src')
    Set-Content -LiteralPath $manifest -Value @(
        '[package]', 'name = "audiolib_amd64_probe"', 'version = "0.0.0"', 'edition = "2021"', 'publish = false', '[workspace]'
    ) -Encoding utf8NoBOM
    Set-Content -LiteralPath (Join-Path $project 'Cargo.lock') -Value @(
        'version = 4', '[[package]]', 'name = "audiolib_amd64_probe"', 'version = "0.0.0"'
    ) -Encoding utf8NoBOM
    Set-Content -LiteralPath (Join-Path $project 'src/lib.rs') -Value 'pub fn probe() -> u32 { 1 }' -Encoding utf8NoBOM

    $cleaner = Join-Path $PSScriptRoot 'clean-build-artifacts.ps1'
    $registration = & $cleaner -Action Register -Root $root -TargetDirectory $probeTarget | ConvertFrom-Json -AsHashtable
    if ($LASTEXITCODE -ne 0 -or $registration.status -cne 'registered' -or
        (@(Get-ChildItem -LiteralPath $probeTarget -Force).Name -join ',') -cne '.audiolib-build-owner.json') {
        throw "The AMD64 Beta probe could not register an empty cache. Evidence at $probeRoot."
    }
    $reportPath = Join-Path $runPath 'amd64-beta-probe.json'
    Assert-AudioLibUnlinkedPath $reportPath
    if (Test-Path -LiteralPath $reportPath) { [IO.File]::Delete($reportPath) }
    $probeLease = Enter-AudioLibBuildLease $root
    try {
        $commandFile = Join-Path $probeRoot 'command.json'
        [ordered]@{
            root=$root; lock_path=(Join-Path $probeRoot 'child.lock'); shared_stage_lock_path=$stageLockPath
            command='cargo'; arguments=@('build','--offline','--locked','--release','--target',$triple,
                '--target-dir',$probeTarget,'--manifest-path',$manifest)
        } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $commandFile -Encoding utf8NoBOM
        $start = [Diagnostics.ProcessStartInfo]::new((Join-Path $PSHOME ('pwsh' + $(if ($IsWindows) { '.exe' } else { '' }))))
        $start.UseShellExecute = $false
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        # Empty wrapper strings break Cargo's rustc fingerprint cache on Linux.
        $start.Environment['RUSTC'] = $rustcPath
        [void]$start.Environment.Remove('RUSTC_WRAPPER')
        [void]$start.Environment.Remove('RUSTC_WORKSPACE_WRAPPER')
        $start.Environment['CARGO_TARGET_DIR'] = $probeTarget
        $start.Environment['CARGO_BUILD_BUILD_DIR'] = $probeTarget
        $start.Environment['CARGO_ENCODED_RUSTFLAGS'] = $flags.rust_flags -join [char]31
        foreach ($argument in @('-NoProfile','-File',(Join-Path $PSScriptRoot 'release-stage.ps1'),'-CommandFile',$commandFile)) {
            $start.ArgumentList.Add($argument)
        }
        $process = [Diagnostics.Process]::Start($start)
        try {
            $stdout = $process.StandardOutput.ReadToEndAsync()
            $stderr = $process.StandardError.ReadToEndAsync()
            $process.WaitForExit()
            $stdout.GetAwaiter().GetResult() | Set-Content -LiteralPath (Join-Path $probeRoot 'build.stdout.log')
            $stderr.GetAwaiter().GetResult() | Set-Content -LiteralPath (Join-Path $probeRoot 'build.stderr.log')
            if ($process.ExitCode -ne 0) { throw "AMD64 Beta probe build failed. Evidence at $probeRoot." }
        } finally { $process.Dispose() }
    } finally { $probeLease.Dispose() }

    $infoPath = Join-Path $probeTarget '.rustc_info.json'
    $info = Read-AudioLibAmd64Receipt $infoPath 65536
    $expected = ($compiler -join [char]10).TrimEnd()
    $versionEvidence = if ($info -and $info.outputs -is [Collections.IDictionary]) {
        @($info.outputs.Values | Where-Object {
            $_.success -is [bool] -and $_.success -and $_.code -eq 0 -and
            $_.stdout -is [string] -and $_.stdout.Replace([string][char]13,'').TrimEnd() -ceq $expected
        })
    }
    if (!$versionEvidence) {
        throw "The empty AMD64 Beta target lacks Cargo evidence for the pinned compiler. Evidence at $probeRoot."
    }
    $compilerHash = (Get-FileHash -LiteralPath $infoPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $cleanup = & $cleaner -Action Run -Mode Intermediate -MaxGiB 0 -Root $root -TargetDirectory $probeTarget | ConvertFrom-Json -AsHashtable
    if ($LASTEXITCODE -ne 0 -or $cleanup.status -cne 'passed' -or $cleanup.ownership -cne 'registered' -or
        $cleanup.target -cne $probeTarget -or $cleanup.removed_bytes -le 0) {
        throw "The empty AMD64 Beta target did not pass owned intermediate cleanup. Evidence at $probeRoot."
    }

    Assert-AudioLibUnlinkedPath $runPath
    $null = [IO.Directory]::CreateDirectory($runPath)
    $report = [ordered]@{
        schema_version=1; status='passed'; tag=$Tag; commit=$commit; target=$triple
        input_sha256=$env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256; rustup_toolchain=$toolchain
        compiler_selection=$compilerSelection; compiler_info_sha256=$compilerHash
        ownership=$cleanup.ownership; cleanup_status=$cleanup.status; removed_bytes=$cleanup.removed_bytes
    }
    Assert-AudioLibUnlinkedPath $probeRoot
    if ([IO.Path]::GetDirectoryName($probeRoot) -cne $cache -or
        [IO.Path]::GetFileName($probeRoot) -cnotmatch '^amd64-beta-probe-[0-9a-f]{32}$' -or
        @(Get-ChildItem -LiteralPath $probeRoot -Recurse -Force -Attributes ReparsePoint).Count) {
        throw 'Refusing to remove the AMD64 Beta fixture outside its owned directory.'
    }
    Remove-Item -LiteralPath $probeRoot -Recurse -Force
    Write-AudioLibAmd64Receipt $reportPath $report
    $report | ConvertTo-Json -Compress -Depth 5
}
