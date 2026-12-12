# tools/release-linux-amd64.ps1
# Select the persistent x86_64 Linux lane and delegate to the native release plan.
#Requires -Version 7.3
[CmdletBinding()]
param(
    [ValidateSet('Plan','Probe','Register','Run')][string]$Action = 'Plan',
    [ValidatePattern('^v\d+\.\d+\.\d+(?:-(?:beta|rc)\.(?:0|[1-9]\d*))?$')][string]$Tag,
    [Parameter(Mandatory)][string]$CacheRoot,
    [Parameter(Mandatory)][string]$ExpectedHostName,
    [ValidateRange('Positive')][double]$BuildCacheLimitGiB = 8,
    [string]$BaselineReceipt,
    [string]$ChecksFile,
    [switch]$DeferCleanup
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
Set-StrictMode -Version Latest

if ((& uname -s) -cne 'Linux' -or (& uname -m) -cne 'x86_64') {
    throw 'Use the Linux AMD64 host or its Linux/AMD64 builder container.'
}
if ([Environment]::MachineName -cne $ExpectedHostName) {
    throw 'Use the fixed Linux AMD64 host name registered for this cache.'
}
if (!$Tag -and $Action -ne 'Register') { throw 'Supply the release -Tag for Plan, Probe or Run.' }
if ($DeferCleanup -and $Action -ne 'Run') { throw 'DeferCleanup applies only to Run.' }
if (![double]::IsFinite($BuildCacheLimitGiB) -or $BuildCacheLimitGiB -gt 100000) {
    throw 'BuildCacheLimitGiB must be finite and no greater than 100000.'
}

. (Join-Path $PSScriptRoot 'build-cache.ps1')
. (Join-Path $PSScriptRoot 'server-release-flags.ps1')
. (Join-Path $PSScriptRoot 'release-cargo-compiler.ps1')
$root = Get-AudioLibCanonicalPath (Split-Path -Parent $PSScriptRoot)
if (![IO.Path]::IsPathFullyQualified($CacheRoot)) { throw 'CacheRoot must be an absolute mounted directory.' }
$cache = Get-AudioLibCanonicalPath $CacheRoot
Assert-AudioLibUnlinkedPath $cache
if (!(Test-Path -LiteralPath $cache -PathType Container) -or $cache -eq [IO.Path]::GetPathRoot($cache)) {
    throw 'Mount the dedicated persistent Linux AMD64 cache directory first.'
}
$separator = [IO.Path]::DirectorySeparatorChar
$protected = @($root, $env:CARGO_HOME, $env:RUSTUP_HOME, $env:AUDIOLIB_DATA_DIR, $env:AUDIOLIB_BETA_DATA_DIR)
$userProfile = [Environment]::GetFolderPath('UserProfile')
if ($userProfile) {
    $protected += @((Join-Path $userProfile '.cargo'), (Join-Path $userProfile '.rustup'))
}
foreach ($path in $protected) {
    if (!$path) { continue }
    $canonical = Get-AudioLibCanonicalPath $path
    if ($cache -ceq $canonical -or $cache.StartsWith($canonical + $separator,[StringComparison]::Ordinal) -or
        $canonical.StartsWith($cache + $separator,[StringComparison]::Ordinal)) {
        throw 'CacheRoot must be separate from the checkout, toolchain, Cargo registry and application data.'
    }
}
$target = Join-Path $cache 'target-linux-amd64'
$ownerPath = Join-Path $target '.audiolib-build-owner.json'
Assert-AudioLibUnlinkedPath $ownerPath
if ((Test-Path -LiteralPath $target) -and !(Test-Path -LiteralPath $target -PathType Container)) {
    throw 'Linux AMD64 target must be a directory.'
}
$checkout = & git -C $root rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0 -or (Get-AudioLibCanonicalPath $checkout) -cne $root) {
    throw 'Use the fixed AudioLib release checkout as the source.'
}
$triple = 'x86_64-unknown-linux-gnu'
$savedRustupToolchain = $env:RUSTUP_TOOLCHAIN
$savedCompilerCache = $env:CARGO_CACHE_RUSTC_INFO
$stageLockPath = Join-Path $cache '.audiolib-linux-amd64-stage.lock'
$lease = $null
$owner = $null
$savedTarget = $env:CARGO_TARGET_DIR
$savedBuildDirectory = $env:CARGO_BUILD_BUILD_DIR
$savedBuildTarget = $env:CARGO_BUILD_TARGET
$savedBuildInputsKey = $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256
$savedCargoVerbose = $env:CARGO_TERM_VERBOSE
try {
    if ($Action -ne 'Register') {
        if ($env:CARGO_HOME -cne '/cache/audiolib-cargo') {
            throw 'Linux AMD64 CARGO_HOME must be the persistent registry mount /cache/audiolib-cargo.'
        }
        Push-Location -LiteralPath $root
        try {
            Assert-AudioLibCargoCompilerPolicy
            $rustcPaths = @(& rustup which rustc)
            if ($LASTEXITCODE -ne 0 -or $rustcPaths.Count -ne 1 -or
                ![IO.Path]::IsPathFullyQualified($rustcPaths[0]) -or !(Test-Path -LiteralPath $rustcPaths[0] -PathType Leaf)) {
                throw 'Could not resolve the pinned Rust compiler with rustup in the release checkout.'
            }
            $rustcPath = $rustcPaths[0]
            $active = @(& rustup show active-toolchain)
            if ($LASTEXITCODE -ne 0 -or $active.Count -ne 1 -or $active[0] -cnotmatch '^([A-Za-z0-9._-]+-x86_64-unknown-linux-gnu)(?:\s|$)') {
                throw 'Could not determine the full AMD64 Rustup toolchain name in the release checkout.'
            }
            $toolchain = $Matches[1]
            $explicitRustc = @(& rustup which --toolchain $toolchain rustc)
            if ($LASTEXITCODE -ne 0 -or $explicitRustc.Count -ne 1 -or $explicitRustc[0] -cne $rustcPath) {
                throw 'The fully qualified AMD64 Rustup toolchain does not resolve the verified rustc.'
            }
            if ($null -ne $env:CARGO_CACHE_RUSTC_INFO -and $env:CARGO_CACHE_RUSTC_INFO -cne '1') {
                throw 'AMD64 requires the Cargo rustc information cache to be enabled.'
            }
            $env:RUSTUP_TOOLCHAIN = $toolchain
            $env:CARGO_CACHE_RUSTC_INFO = '1'
            $compiler = & $rustcPath -vV
            if ($LASTEXITCODE -ne 0 -or $compiler -cnotcontains "host: $triple") {
                throw "Select the pinned native $triple Rust toolchain before using this lane."
            }
            $cargoVersion = @(& cargo --version)
            if ($LASTEXITCODE -ne 0 -or $cargoVersion.Count -ne 1 -or $cargoVersion[0] -cnotmatch '^cargo \d+\.\d+\.\d+ ') {
                throw 'Could not determine the pinned Cargo version.'
            }
        } finally { Pop-Location }
    }

    if ($Action -ne 'Plan') {
        # Different container work volumes can have the same checkout path but
        # different Git lock files. Hold this shared-volume lock through cleanup.
        $lockPath = Join-Path $cache '.audiolib-linux-amd64-release.lock'
        Assert-AudioLibUnlinkedPath $lockPath
        try {
            $lease = [IO.File]::Open($lockPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
        } catch [IO.IOException] {
            throw 'The Linux AMD64 cache is busy or its lease cannot be opened. Check the existing runner first.'
        }
        # An interrupted supervisor releases its lock before its child necessarily exits.
        Assert-AudioLibUnlinkedPath $stageLockPath
        try {
            $stageProbe = [IO.File]::Open($stageLockPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
            $stageProbe.Dispose()
        } catch [IO.IOException] {
            throw 'A previous Linux AMD64 release stage is still active or its shared cache lease cannot be opened.'
        }
        Assert-AudioLibUnlinkedPath $ownerPath
        if (Test-Path -LiteralPath $ownerPath) {
            $ownerEntry = Get-Item -LiteralPath $ownerPath -Force
            if ($ownerEntry.PSIsContainer -or $ownerEntry.Length -gt 16384) { throw 'Invalid build cache owner marker.' }
            $owner = Get-Content -LiteralPath $ownerPath -Raw | ConvertFrom-Json -AsHashtable
            $identity = Get-AudioLibBuildPathHash (Get-AudioLibBuildCommonDirectory $root)
            if ($owner.schema_version -ne 1 -or $owner.owner_id -cne $identity -or $owner.host -cne $ExpectedHostName) {
                throw 'Linux AMD64 cache belongs to a different checkout path or host.'
            }
        } elseif ($Action -eq 'Run') {
            throw 'Register the empty dedicated Linux AMD64 target before Run.'
        }
        if ($Action -eq 'Register') {
            if ($owner) {
                @{status='registered'; reused=$true; target=$target} | ConvertTo-Json -Compress
                exit 0
            }
            & (Join-Path $PSScriptRoot 'clean-build-artifacts.ps1') -Action Register -Root $root -TargetDirectory $target
            exit $LASTEXITCODE
        }
    }

    # Cargo may otherwise place intermediates and .rustc_info.json outside the registered target.
    $env:CARGO_TARGET_DIR = $target
    $env:CARGO_BUILD_BUILD_DIR = $target
    $env:CARGO_BUILD_TARGET = $triple
    if ($env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID -cnotmatch '^sha256:[a-f0-9]{64}$') {
        throw 'Launch the AMD64 build with run-release-container.ps1 and its pinned -ExpectedImageId.'
    }
    if (!$BaselineReceipt -or ![IO.Path]::IsPathFullyQualified($BaselineReceipt)) {
        throw 'Supply -BaselineReceipt with the absolute path to the previous accepted AMD64 build input receipt.'
    }
    Assert-AudioLibUnlinkedPath $BaselineReceipt
    $baselineFile = Get-Item -LiteralPath $BaselineReceipt -Force
    if ($baselineFile.PSIsContainer -or $baselineFile.Length -gt 65536) { throw 'Invalid AMD64 baseline receipt file.' }
    $baseline = Get-Content -LiteralPath $BaselineReceipt -Raw | ConvertFrom-Json -AsHashtable
    if ($baseline.schema_version -notin @(1, 2) -or $baseline.status -cne 'passed' -or
        $baseline.tag -cnotmatch '^v\d+\.\d+\.\d+(?:-(?:beta|rc)\.\d+)?$' -or $baseline.commit -cnotmatch '^[a-f0-9]{40}$' -or
        $baseline.archive_sha256 -cnotmatch '^[a-f0-9]{64}$' -or $baseline.inputs -isnot [Collections.IDictionary]) {
        throw 'Invalid AMD64 baseline receipt identity.'
    }
    $flags = Get-AudioLibServerReleaseFlags $root $triple
    $inputs = [ordered]@{
        builder_image_id=$env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID
        rustc=@($compiler)
        cargo=$cargoVersion[0]
        cargo_home=$env:CARGO_HOME
        rust_flags=$flags.rust_flags
        native_flags=$flags.native_flags
    }
    $differences = @(foreach ($name in $inputs.Keys) {
        if ((ConvertTo-Json -InputObject $inputs[$name] -Compress) -cne (ConvertTo-Json -InputObject $baseline.inputs[$name] -Compress)) { $name }
    })
    # Schema 2 records the selected wrapper paths. An empty string means none.
    $compilerSelection = [ordered]@{rustc_path=$rustcPath; rustc_wrapper=''; rustc_workspace_wrapper=''}
    if ($baseline.schema_version -eq 2) {
        if ($baseline.compiler_selection -isnot [Collections.IDictionary]) {
            throw 'Invalid AMD64 baseline compiler selection.'
        }
        foreach ($name in $compilerSelection.Keys) {
            if (!$baseline.compiler_selection.Contains($name) -or $baseline.compiler_selection[$name] -isnot [string] -or
                $baseline.compiler_selection[$name] -cne $compilerSelection[$name]) { $differences += $name }
        }
    }
    if ($differences.Count) {
        throw "AMD64 build input drift against $($baseline.tag): $($differences -join ', '). Inspect the previous receipt before building."
    }
    $inputBytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject ([ordered]@{
        inputs=$inputs; compiler_selection=$compilerSelection
    }) -Compress -Depth 5))
    $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($inputBytes)).ToLowerInvariant()
    $env:CARGO_TERM_VERBOSE = 'true'
    if ($Action -in @('Run','Probe')) {
        $commit = & git -C $root rev-parse HEAD
        if ($LASTEXITCODE -ne 0 -or $commit -cnotmatch '^[a-f0-9]{40}$') { throw 'Could not freeze the AMD64 release commit.' }
    }
    $runDirectory = ".rust-validation/release-pipeline/$Tag/linux-x64-server"
    $runPath = Join-Path $root $runDirectory
    if ($Action -eq 'Probe') {
        . (Join-Path $PSScriptRoot 'release-linux-amd64-receipts.ps1')
        . (Join-Path $PSScriptRoot 'release-linux-amd64-probe.ps1')
        Invoke-AudioLibAmd64EmptyTargetProbe
        exit 0
    }

    $arguments = @{
        Action=$Action; Tag=$Tag; Root=$root
        PlanFile='tools/release-plans/server-unix.json'
        RunDirectory=$runDirectory
        BuildCacheLimitGiB=$BuildCacheLimitGiB
        SharedStageLockPath=$stageLockPath
        PinnedRustc=$rustcPath
    }
    if ($ChecksFile) { $arguments.ChecksFile = $ChecksFile }
    if ($Action -eq 'Plan') {
        & (Join-Path $PSScriptRoot 'release-pipeline.ps1') @arguments
        exit $LASTEXITCODE
    }

    . (Join-Path $PSScriptRoot 'release-linux-amd64-receipts.ps1')
    $activityPath = Join-Path $cache '.audiolib-linux-amd64-cache-activity.json'
    $cleanupPath = Join-Path $runPath 'amd64-cache-cleanup.json'
    $statePath = Join-Path $runPath 'state.json'
    $inputKey = $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256
    $activity = Read-AudioLibAmd64Receipt $activityPath 4096
    $previousState = Read-AudioLibAmd64Receipt $statePath 4194304
    $previousStages = if ($previousState -and $previousState.Contains('cache')) { $previousState.cache } elseif ($previousState) { $previousState.stages }
    if ($DeferCleanup) {
        $arguments.CleanBuildArtifacts = $false
    } elseif ($previousStages -and $previousStages.Contains('build-cache-cleanup') -and
        (!$activity -or $activity.status -cne 'clean' -or $activity.tag -cne $Tag -or
            $activity.commit -cne $commit -or $activity.input_key -cne $inputKey)) {
        # The persistent target may contain later work from another run. Do not
        # accept an old successful cleanup from this tag's isolated pipeline state.
        $arguments.CleanBuildArtifacts = $true
    }
    Assert-AudioLibUnlinkedPath $cleanupPath
    if (Test-Path -LiteralPath $cleanupPath) { [IO.File]::Delete($cleanupPath) }
    Write-AudioLibAmd64Receipt $activityPath @{status='pending';tag=$Tag;commit=$commit;input_key=$inputKey}
    & (Join-Path $PSScriptRoot 'release-pipeline.ps1') @arguments
    $pipelineExit = $LASTEXITCODE
    if ($pipelineExit) { exit $pipelineExit }

    $handoff = Save-AudioLibAmd64NativeHandoff $root $runPath $Tag $commit $triple
    if ($DeferCleanup) {
        @{status='native-accepted'; cleanup_status='pending'; handoff="$runDirectory/native-handoff"} | ConvertTo-Json -Compress
        exit 0
    }

    $cleanup = Get-AudioLibAmd64CleanupProof $statePath $target $BuildCacheLimitGiB $commit
    Write-AudioLibAmd64Receipt (Join-Path $runPath 'amd64-build-inputs.json') ([ordered]@{
        schema_version=2; status='passed'; tag=$Tag; commit=$commit
        archive_sha256=$handoff.archive_sha256
        image_provenance='host-verified-for-this-build'; inputs=$inputs; compiler_selection=$compilerSelection
    })
    Write-AudioLibAmd64Receipt $activityPath @{status='clean';tag=$Tag;commit=$commit;input_key=$inputKey}
    Write-AudioLibAmd64Receipt $cleanupPath ([ordered]@{
        schema_version=1; status='passed'; tag=$Tag; commit=$commit; archive_sha256=$handoff.archive_sha256
        cleanup_stage_status=$cleanup.stage_status; cache_budget_gib=$BuildCacheLimitGiB
        cache_remaining_bytes=$cleanup.remaining_bytes; budget_met=$true
    })
    exit 0
} finally {
    $env:CARGO_TARGET_DIR = $savedTarget
    $env:CARGO_BUILD_BUILD_DIR = $savedBuildDirectory
    $env:CARGO_BUILD_TARGET = $savedBuildTarget
    $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256 = $savedBuildInputsKey
    $env:CARGO_TERM_VERBOSE = $savedCargoVerbose
    $env:RUSTUP_TOOLCHAIN = $savedRustupToolchain
    $env:CARGO_CACHE_RUSTC_INFO = $savedCompilerCache
    if ($lease) { $lease.Dispose() }
}
