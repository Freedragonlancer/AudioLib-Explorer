# tools/test-release-linux-amd64.ps1
# Offline Linux AMD64 routing and interruption tests with synthetic Git/cache.
#Requires -Version 7.3
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Assert-ExpectedFailure([scriptblock]$Command, [string]$Pattern) {
    try { $message = & $Command | Out-String; $code = $LASTEXITCODE }
    catch { $message = $_.Exception.Message; $code = 1 }
    if (!$code -or $message -notmatch $Pattern) { throw "Unexpected result for failure matching $Pattern. $message" }
}

$linux = 'Linux'
$architecture = 'x86_64'
$compilerHost = 'x86_64-unknown-linux-gnu'
$compilerVersion = '1.97.1'
$cargoCommit = 'cccccccc'
function uname {
    $global:LASTEXITCODE = 0
    switch ($args[0]) {
        '-s' { $linux }
        '-m' { $architecture }
        default { throw "Unexpected uname arguments." }
    }
}
function rustc {
    if ($args.Count -ne 1 -or $args[0] -cne '-vV') { throw 'Unexpected rustc arguments.' }
    $global:LASTEXITCODE = 0
    "rustc $compilerVersion"
    "binary: rustc"
    "release: $compilerVersion"
    if ((Get-Location).ProviderPath -ceq $caller) { 'host: aarch64-unknown-linux-gnu' }
    else { "host: $compilerHost" }
}
function cargo {
    $global:LASTEXITCODE = 0
    if ($args.Count -eq 1 -and $args[0] -ceq '--version') {
        "cargo 1.97.1 ($cargoCommit 2026-06-30)"
        return
    }
    if ($args -cnotcontains 'locate-project' -or $args -cnotcontains '--offline') {
        throw 'Unexpected Cargo compiler configuration probe.'
    }
    $probeSuffix = if ($args -ccontains 'build.rustc=[true]') { '=[true]' } else { '.audiolib-probe=false' }
    $keys = @('build.rustc','build.rustc-wrapper','build.rustc-workspace-wrapper') + @($compilerSelectors | ForEach-Object { "env.$_" })
    foreach ($key in $keys) {
        if ($args -cnotcontains ($key + $probeSuffix)) { throw "Missing Cargo compiler configuration probe: $key" }
    }
    if ((Get-Location).ProviderPath -cne $source) { throw 'Cargo compiler configuration probe did not use the release checkout.' }
    Join-Path $source 'Cargo.toml'
}
function rustup {
    $global:LASTEXITCODE = 0
    switch ($args -join ' ') {
        'which rustc' { $rustcPath }
        'show active-toolchain' { '1.97.1-x86_64-unknown-linux-gnu (directory override)' }
        'which --toolchain 1.97.1-x86_64-unknown-linux-gnu rustc' { $rustcPath }
        default { throw 'Unexpected rustup invocation.' }
    }
}
# Register against a fixture process table, independent of unrelated compilers
# on the host. The cross-tag test below starts real owned child processes.
function Get-Process {}

$tempParent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$fixture = Join-Path $tempParent ('AudioLibLinuxReleaseTest-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $fixture
$savedEnvironment = @{}
$nativeFlag = 'CXXFLAGS_x86_64-unknown-linux-gnu'
$compilerSelectors = @('RUSTC','CARGO_BUILD_RUSTC','RUSTC_WRAPPER','CARGO_BUILD_RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER')
foreach ($name in @('CARGO_HOME','AUDIOLIB_RELEASE_BUILDER_IMAGE_ID','CARGO_ENCODED_RUSTFLAGS','AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256','CARGO_TERM_VERBOSE','RUSTUP_TOOLCHAIN','CARGO_CACHE_RUSTC_INFO','CARGO_BUILD_BUILD_DIR','PATH','AUDIOLIB_MOCK_PROBE_RESULT',$nativeFlag) + $compilerSelectors) {
    $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
}
try {
    foreach ($name in $compilerSelectors) { [Environment]::SetEnvironmentVariable($name, [NullString]::Value) }
    $env:CARGO_HOME = '/cache/audiolib-cargo'
    $env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID = 'sha256:' + ('b' * 64)
    $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256 = 'parent-before-release'
    $env:CARGO_TERM_VERBOSE = 'false'
    $env:RUSTUP_TOOLCHAIN = '1.97.1'
    $env:CARGO_CACHE_RUSTC_INFO = $null
    $outsideBuild = Join-Path $fixture 'unregistered-build'
    $env:CARGO_BUILD_BUILD_DIR = $outsideBuild
    $source = Join-Path $fixture 'source'
    $tools = Join-Path $source 'tools'
    $cache = Join-Path $fixture 'cache'
    $otherCache = Join-Path $fixture 'other-cache'
    $caller = Join-Path $fixture 'other-checkout'
    $rustcPath = Join-Path $fixture 'synthetic-rustc.ps1'
    Set-Content -LiteralPath $rustcPath -Value '& rustc @args'
    $null = New-Item -ItemType Directory -Path $tools,$cache,$otherCache,$caller
    foreach ($fileName in 'release-linux-amd64.ps1','build-cache.ps1','clean-build-artifacts.ps1','server-release-flags.ps1','release-cargo-compiler.ps1','release-stage.ps1','release-linux-amd64-probe.ps1','release-linux-amd64-receipts.ps1') {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $fileName) -Destination $tools
    }
    Set-Content -LiteralPath (Join-Path $source 'Cargo.toml') -Value '[workspace]', 'members = ["crates/audiolib-core"]'
    & git -C $source init --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Could not initialize owned fixture repo.' }
    & git -C $source -c user.name=AudioLib -c user.email=fixture@example.invalid -c commit.gpgSign=false commit --quiet --allow-empty -m 'Synthetic release baseline'
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the synthetic baseline commit.' }
    $fixtureCommit = & git -C $source rev-parse HEAD
    & git -C $caller init --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Could not initialize the synthetic caller checkout.' }
    Set-Content -LiteralPath (Join-Path $tools 'release-pipeline.ps1') -Value @(
        'param($Action,$Tag,$Root,$PlanFile,$RunDirectory,$BuildCacheLimitGiB,$ChecksFile,$SharedStageLockPath,$PinnedRustc,[switch]$CleanBuildArtifacts=$true)',
        'if ($Action -eq "Run") {',
        '    $run = Join-Path $Root $RunDirectory',
        '    & (Join-Path $PSScriptRoot "synthetic-accept.ps1") -Tag $Tag -ReportPath (Join-Path $run "server-validation.json")',
        '    if($CleanBuildArtifacts){',
        '        $commit = git -C $Root rev-parse HEAD',
        '        $attempt=Join-Path $run ("attempts/build-cache-cleanup-"+("a"*32))',
        '        $null=[IO.Directory]::CreateDirectory($attempt)',
        '        @{schema_version=1;action="Run";mode="Intermediate";status="passed";ownership="registered";target=$env:CARGO_TARGET_DIR;max_gib=$BuildCacheLimitGiB;remaining_bytes=123;budget_met=$true} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $attempt "stdout.log")',
        '        @{status="passed";commit=$commit;stages=@{"build-cache-cleanup"=@{status="passed";source_commit=$commit;log_directory=$attempt}}}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $run "state.json")',
        '    }',
        '}',
        '@{action=$Action;tag=$Tag;root=$Root;plan=$PlanFile;run=$RunDirectory;budget=$BuildCacheLimitGiB;checks=$ChecksFile;target=$env:CARGO_TARGET_DIR;build_dir=$env:CARGO_BUILD_BUILD_DIR;triple=$env:CARGO_BUILD_TARGET;input_hash=$env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256;verbose_cargo=$env:CARGO_TERM_VERBOSE;compiler=$PinnedRustc}|ConvertTo-Json -Compress',
        'exit 0'
    )
    Set-Content -LiteralPath (Join-Path $tools 'synthetic-accept.ps1') -Value @'
param([string]$Tag, [string]$ReportPath)
$null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($ReportPath))
$commit = & git -C (Split-Path -Parent $PSScriptRoot) rev-parse HEAD
if ($Tag -ceq 'v1.2.8') { $commit = 'b' * 40 }
$archiveDirectory = Join-Path (Split-Path -Parent $PSScriptRoot) 'dist/latest'
$null = [IO.Directory]::CreateDirectory($archiveDirectory)
$archivePath = Join-Path $archiveDirectory "AudioLibServer-$Tag-linux-x64.tar.gz"
[IO.File]::WriteAllText($archivePath, "native fixture $Tag")
$archiveHash = (Get-FileHash -LiteralPath $archivePath).Hash.ToLowerInvariant()
[IO.File]::WriteAllText(($archivePath + '.sha256'), "$archiveHash  $([IO.Path]::GetFileName($archivePath))")
$proof = @{success=$true; tag=$Tag; version=$Tag.Substring(1); target='x86_64-unknown-linux-gnu'; commit=$commit
    archive_sha256=$archiveHash; binary_sha256=('a' * 64); migrator_sha256=('b' * 64)}
$proof | ConvertTo-Json -Compress | Set-Content -LiteralPath $ReportPath
$proof | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $archiveDirectory "AudioLibServer-$Tag-linux-x64-report.json")
'@
    . (Join-Path $tools 'build-cache.ps1')
    . (Join-Path $tools 'server-release-flags.ps1')

    function Write-FixtureBaseline([string]$Path, [string]$TargetPath) {
        $targetBefore = $env:CARGO_TARGET_DIR
        try {
            $env:CARGO_TARGET_DIR = $TargetPath
            $flags = Get-AudioLibServerReleaseFlags $source 'x86_64-unknown-linux-gnu'
            @{
                schema_version=1; status='passed'; tag='v1.2.2'; commit=$fixtureCommit; archive_sha256=('d' * 64)
                inputs=@{builder_image_id=$env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID; rustc=@(rustc -vV); cargo=(cargo --version); cargo_home=$env:CARGO_HOME;
                    rust_flags=$flags.rust_flags; native_flags=$flags.native_flags}
            } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Path
        } finally { $env:CARGO_TARGET_DIR = $targetBefore }
    }

    $route = Join-Path $tools 'release-linux-amd64.ps1'
    $hostName = [Environment]::MachineName
    $target = Join-Path $cache 'target-linux-amd64'
    $marker = Join-Path $target '.audiolib-build-owner.json'
    $lease = Join-Path $cache '.audiolib-linux-amd64-release.lock'
    $priorTarget = $env:CARGO_TARGET_DIR
    $priorTriple = $env:CARGO_BUILD_TARGET

    Assert-ExpectedFailure { & $route -Action Run -Tag v1.2.3 -CacheRoot $cache -ExpectedHostName $hostName } 'Register the empty dedicated'
    if (Test-Path -LiteralPath $target) { throw 'Unregistered run created a target.' }
    Assert-ExpectedFailure { & $route -Tag v1.2.3 -CacheRoot $source -ExpectedHostName $hostName } 'separate from the checkout'
    Assert-ExpectedFailure { & $route -Tag v1.2.3 -CacheRoot $cache -ExpectedHostName "$hostName-wrong" } 'fixed Linux AMD64 host name'
    $architecture = 'aarch64'
    Assert-ExpectedFailure { & $route -Tag v1.2.3 -CacheRoot $cache -ExpectedHostName $hostName } 'Linux AMD64 host'
    $architecture = 'x86_64'
    $compilerHost = 'aarch64-unknown-linux-gnu'
    Assert-ExpectedFailure { & $route -Tag v1.2.3 -CacheRoot $cache -ExpectedHostName $hostName } 'native x86_64-unknown-linux-gnu'
    $compilerHost = 'x86_64-unknown-linux-gnu'
    $baseline = Join-Path $fixture 'previous.json'
    $previewBaseline = Join-Path $fixture 'preview-previous.json'
    Write-FixtureBaseline $baseline $target
    Write-FixtureBaseline $previewBaseline (Join-Path $otherCache 'target-linux-amd64')

    Push-Location -LiteralPath $caller
    try {
        $preview = & $route -Tag v1.2.3 -CacheRoot $otherCache -ExpectedHostName $hostName -BuildCacheLimitGiB 6.5 -ChecksFile 'private-checks.json' -BaselineReceipt $previewBaseline | ConvertFrom-Json
        if ((Get-Location).ProviderPath -cne $caller) { throw 'The release toolchain probe changed the caller checkout.' }
    } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0 -or $preview.action -cne 'Plan' -or $preview.plan -cne 'tools/release-plans/server-unix.json' -or
        $preview.run -cne '.rust-validation/release-pipeline/v1.2.3/linux-x64-server' -or $preview.root -cne $source -or
        $preview.target -cne (Join-Path $otherCache 'target-linux-amd64') -or $preview.triple -cne $compilerHost -or
        $preview.budget -ne 6.5 -or $preview.checks -cne 'private-checks.json' -or $preview.compiler -cne $rustcPath -or
        @(Get-ChildItem -LiteralPath $otherCache -Force).Count) {
        throw 'Plan did not select the native isolated lane and remain read-only.'
    }

    $register = & $route -Action Register -CacheRoot $cache -ExpectedHostName $hostName | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $register.status -cne 'registered' -or !(Test-Path -LiteralPath $marker -PathType Leaf)) {
        throw 'The existing cleaner did not register the empty synthetic cache.'
    }
    $retainedMarker = [IO.File]::ReadAllText($marker)
    $again = & $route -Action Register -CacheRoot $cache -ExpectedHostName $hostName | ConvertFrom-Json
    if (!$again.reused -or [IO.File]::ReadAllText($marker) -cne $retainedMarker) { throw 'Repeat registration changed the owner marker.' }

    $nonempty = Join-Path $otherCache 'target-linux-amd64'
    $null = New-Item -ItemType Directory -Path $nonempty
    $existingCargoTag = Join-Path $nonempty 'CACHEDIR.TAG'
    Set-Content -LiteralPath $existingCargoTag -Value 'Signature: 8a477f597d28d172789f06886806bc55'
    Assert-ExpectedFailure { & $route -Action Register -CacheRoot $otherCache -ExpectedHostName $hostName } 'explicit -AdoptExisting'
    if ((Test-Path -LiteralPath (Join-Path $nonempty '.audiolib-build-owner.json')) -or !(Test-Path -LiteralPath $existingCargoTag)) {
        throw 'Registration claimed or changed the unowned cache.'
    }

    $owner = $retainedMarker | ConvertFrom-Json
    $owner.host = "$hostName-other"
    $owner | ConvertTo-Json | Set-Content -LiteralPath $marker
    Assert-ExpectedFailure { & $route -Action Run -Tag v1.2.3 -CacheRoot $cache -ExpectedHostName $hostName } 'different checkout path or host'
    [IO.File]::WriteAllText($marker,$retainedMarker)

    $held = [IO.File]::Open($lease,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    try {
        Assert-ExpectedFailure { & $route -Action Run -Tag v1.2.4 -CacheRoot $cache -ExpectedHostName $hostName } 'cache is busy'
    } finally { $held.Dispose() }
    foreach ($tag in 'v1.2.3','v1.2.4') {
        $run = & $route -Action Run -Tag $tag -CacheRoot $cache -ExpectedHostName $hostName -BaselineReceipt $baseline | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or $run.action -cne 'Run' -or $run.tag -cne $tag -or $run.run -cne ".rust-validation/release-pipeline/$tag/linux-x64-server" -or
            $run.target -cne $target -or $run.budget -ne 8 -or $run.triple -cne $compilerHost -or
            $run.input_hash -cnotmatch '^[a-f0-9]{64}$' -or $env:AUDIOLIB_RELEASE_AMD64_BUILD_INPUTS_SHA256 -cne 'parent-before-release' -or
            $run.verbose_cargo -cne 'true' -or $env:CARGO_TERM_VERBOSE -cne 'false' -or
            $run.compiler -cne $rustcPath -or $env:RUSTC -or
            $run.build_dir -cne $target -or $env:CARGO_BUILD_BUILD_DIR -cne $outsideBuild -or
            $env:CARGO_TARGET_DIR -cne $priorTarget -or $env:CARGO_BUILD_TARGET -cne $priorTriple) {
            throw 'Run did not use the stable target, tag-specific receipts, and positive budget.'
        }
        $receipt = Get-Content -LiteralPath (Join-Path $source "$($run.run)/amd64-build-inputs.json") -Raw | ConvertFrom-Json
        if ($receipt.schema_version -ne 2 -or $receipt.status -cne 'passed' -or $receipt.tag -cne $tag -or $receipt.commit -cne $fixtureCommit -or
            $receipt.compiler_selection.rustc_path -cne $rustcPath -or $receipt.compiler_selection.rustc_wrapper -cne '' -or
            $receipt.compiler_selection.rustc_workspace_wrapper -cne '' -or
            $receipt.archive_sha256 -cne (Get-FileHash -LiteralPath (Join-Path $source "dist/latest/AudioLibServer-$tag-linux-x64.tar.gz")).Hash.ToLowerInvariant() -or
            $receipt.inputs.builder_image_id -cne $env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID -or $env:RUSTUP_TOOLCHAIN -cne '1.97.1' -or $null -ne $env:CARGO_CACHE_RUSTC_INFO) {
            throw 'Successful native acceptance did not produce a matching build input receipt.'
        }
        $baseline = Join-Path $source "$($run.run)/amd64-build-inputs.json"
    }
    $driftArgs = @{Action='Run'; Tag='v1.2.5'; CacheRoot=$cache; ExpectedHostName=$hostName; BaselineReceipt=$baseline}
    foreach ($name in $compilerSelectors) {
        [Environment]::SetEnvironmentVariable($name, '/alternate/compiler')
        try {
            Assert-ExpectedFailure { & $route @driftArgs } ([regex]::Escape($name))
            if ([Environment]::GetEnvironmentVariable($name) -cne '/alternate/compiler') {
                throw "Compiler policy changed the caller override: $name"
            }
        } finally { [Environment]::SetEnvironmentVariable($name, [NullString]::Value) }
    }
    $previousRustc = $rustcPath
    $rustcPath = Join-Path $fixture 'alternate-rustc.ps1'
    Copy-Item -LiteralPath $previousRustc -Destination $rustcPath
    try { Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*rustc_path' }
    finally { $rustcPath = $previousRustc }
    $env:CARGO_HOME = '/cache/cargo'
    Assert-ExpectedFailure { & $route @driftArgs } 'CARGO_HOME must be'
    $env:CARGO_HOME = '/cache/audiolib-cargo'
    $env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID = 'sha256:' + ('c' * 64)
    $driftArgs.Action = 'Plan'
    Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*builder_image_id'
    $driftArgs.Action = 'Run'
    $env:AUDIOLIB_RELEASE_BUILDER_IMAGE_ID = 'sha256:' + ('b' * 64)
    $compilerVersion = '1.98.0'
    Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*rustc'
    $compilerVersion = '1.97.1'
    $cargoCommit = 'different'
    Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*cargo'
    $cargoCommit = 'cccccccc'
    $env:CARGO_ENCODED_RUSTFLAGS = '--remap-path-prefix=/different=/audiolib/source'
    Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*rust_flags'
    $env:CARGO_ENCODED_RUSTFLAGS = $savedEnvironment.CARGO_ENCODED_RUSTFLAGS
    [Environment]::SetEnvironmentVariable($nativeFlag, '-ffile-prefix-map=/different=/audiolib/source')
    Assert-ExpectedFailure { & $route @driftArgs } 'input drift.*native_flags'
    [Environment]::SetEnvironmentVariable($nativeFlag, $savedEnvironment[$nativeFlag])
    if (Test-Path -LiteralPath (Join-Path $source '.rust-validation/release-pipeline/v1.2.5')) {
        throw 'A drifting AMD64 input entered the release pipeline.'
    }
    $driftArgs.Tag = 'v1.2.8'
    Assert-ExpectedFailure { & $route @driftArgs } 'did not produce a matching native package and acceptance receipt'
    if (Test-Path -LiteralPath (Join-Path $source '.rust-validation/release-pipeline/v1.2.8/linux-x64-server/amd64-build-inputs.json')) {
        throw 'A native report from a different commit was stamped as a successful baseline.'
    }

    $fakeTools = Join-Path $fixture 'probe-tools'
    $null = [IO.Directory]::CreateDirectory($fakeTools)
    Set-Content -LiteralPath (Join-Path $fakeTools 'cargo.ps1') -Value @'
$ErrorActionPreference = 'Stop'
if ($args[0] -cne 'build' -or $args -cnotcontains '--offline' -or $args -cnotcontains '--locked' -or
    $args -cnotcontains '--release' -or $args -cnotcontains 'x86_64-unknown-linux-gnu') { throw 'Unexpected probe command.' }
$target = $args[[array]::IndexOf($args, '--target-dir')+1]
$manifest = $args[[array]::IndexOf($args, '--manifest-path')+1]
$root = Split-Path -Parent (Split-Path -Parent $target)
if ($env:RUSTC -cne (Join-Path (Split-Path -Parent $root) 'synthetic-rustc.ps1') -or
    $env:RUSTC_WRAPPER -cne '' -or $env:RUSTC_WORKSPACE_WRAPPER -cne '' -or
    $env:RUSTUP_TOOLCHAIN -cne '1.97.1-x86_64-unknown-linux-gnu' -or $env:CARGO_CACHE_RUSTC_INFO -cne '1' -or
    $env:CARGO_BUILD_BUILD_DIR -cne $target -or $env:CARGO_TARGET_DIR -cne $target -or
    [IO.Path]::GetDirectoryName($target) -notmatch 'amd64-beta-probe-[a-f0-9]{32}$' -or
    (@(Get-ChildItem -LiteralPath $target -Force).Name -join ',') -cne '.audiolib-build-owner.json' -or
    !$manifest.StartsWith([IO.Path]::GetDirectoryName($target)+[IO.Path]::DirectorySeparatorChar,[StringComparison]::Ordinal) -or
    (Get-Location).ProviderPath -cne (Join-Path (Split-Path -Parent $root) 'source')) {
    throw 'The probe did not use the release compiler, working directory and an empty owned target.'
}
$profile = Join-Path $target 'x86_64-unknown-linux-gnu/release'
$null = New-Item -ItemType Directory -Path (Join-Path $profile '.fingerprint/audiolib_amd64_probe-0123456789abcdef'),(Join-Path $profile 'deps') -Force
[IO.File]::WriteAllText((Join-Path $profile 'deps/libaudiolib_amd64_probe.rlib'),'mock Cargo intermediate')
[IO.File]::WriteAllText((Join-Path $profile 'libaudiolib_amd64_probe.rlib'),'mock released library')
if ($env:AUDIOLIB_MOCK_PROBE_RESULT -ne 'missing') {
    $reported = if ($env:AUDIOLIB_MOCK_PROBE_RESULT -eq 'different') { '1.96.0' } else { '1.97.1' }
    $compiler = @("rustc $reported",'binary: rustc',"release: $reported",'host: x86_64-unknown-linux-gnu') -join [char]10
    @{rustc_fingerprint=42;outputs=@{version=@{success=$true;code=0;stdout=$compiler;stderr=''}}} |
        ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $target '.rustc_info.json')
}
exit 0
'@
    $env:PATH = $fakeTools + [IO.Path]::PathSeparator + $savedEnvironment.PATH
    $probeArgs = @{Action='Probe';Tag='v1.2.9';CacheRoot=$cache;ExpectedHostName=$hostName;BaselineReceipt=$baseline}
    $probeReceipt = Join-Path $source '.rust-validation/release-pipeline/v1.2.9/linux-x64-server/amd64-beta-probe.json'
    $probe = & $route @probeArgs | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $probe.status -cne 'passed' -or $probe.tag -cne 'v1.2.9' -or
        $probe.compiler_info_sha256 -cnotmatch '^[a-f0-9]{64}$' -or $probe.cleanup_status -cne 'passed' -or
        $env:CARGO_BUILD_BUILD_DIR -cne $outsideBuild -or (Test-Path -LiteralPath $outsideBuild) -or
        $probe.ownership -cne 'registered' -or @(Get-ChildItem -LiteralPath $cache -Directory -Filter 'amd64-beta-probe-*').Count -or
        !(Test-Path -LiteralPath $probeReceipt) -or [IO.File]::ReadAllText($marker) -cne $retainedMarker) {
        throw 'Empty-target probe did not prove cleanup while retaining the persistent target.'
    }
    foreach ($failure in 'different','missing') {
        $env:AUDIOLIB_MOCK_PROBE_RESULT = $failure
        Assert-ExpectedFailure { & $route @probeArgs } 'lacks Cargo evidence for the pinned compiler'
        if (Test-Path -LiteralPath $probeReceipt) { throw 'Failed Beta probe left an older success receipt.' }
    }
    $env:AUDIOLIB_MOCK_PROBE_RESULT = $null
    $env:PATH = $savedEnvironment.PATH

    # Exercise Cargo's config merge on an owned fixture. locate-project neither
    # resolves dependencies nor runs rustc, even for the deliberately bad paths.
    $actualCargo = (Get-Command -Name cargo -CommandType Application | Select-Object -First 1).Path
    $configParent = Join-Path $fixture 'configured-workspace'
    $configRoot = Join-Path $configParent 'source'
    $configHome = Join-Path $fixture 'cargo-home'
    $projectConfig = Join-Path $configRoot '.cargo/config.toml'
    $parentConfig = Join-Path $configParent '.cargo/config'
    $homeConfig = Join-Path $configHome 'config.toml'
    $includeConfig = Join-Path $configRoot '.cargo/compiler.toml'
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $projectConfig),(Split-Path -Parent $parentConfig),$configHome
    Set-Content -LiteralPath (Join-Path $configRoot 'Cargo.toml') -Value '[workspace]', 'members = []'
    $priorCargoHome = $env:CARGO_HOME
    try {
        $env:CARGO_HOME = $configHome
        Push-Location -LiteralPath $configRoot
        try {
            & {
                function cargo { & $actualCargo @args }
                . (Join-Path $tools 'release-cargo-compiler.ps1')
                Set-Content -LiteralPath $projectConfig -Value '[build]', 'jobs = 1', 'build-dir = "outside-config"'
                # Check the actual Cargo config precedence, without compiling anything.
                $priorBuildDirectory = $env:CARGO_BUILD_BUILD_DIR
                try {
                    $env:CARGO_BUILD_BUILD_DIR = $run.build_dir
                    $metadata = & $actualCargo metadata --offline --no-deps --format-version 1 |
                        ConvertFrom-Json -AsHashtable
                    if ($LASTEXITCODE -ne 0 -or $metadata.build_directory -cne $target) {
                        throw 'Cargo config redirected intermediates away from the registered target.'
                    }
                } finally { $env:CARGO_BUILD_BUILD_DIR = $priorBuildDirectory }
                Assert-AudioLibCargoCompilerPolicy
                $configDrifts = @(
                    @{Path=$projectConfig; Text=@('[build]', 'rustc = "/alternate/compiler"')}
                    @{Path=$parentConfig; Text=@('build.rustc-wrapper = "/alternate/wrapper"')}
                    @{Path=$homeConfig; Text=@('[build]', '"rustc-workspace-wrapper" = "/alternate/workspace-wrapper"')}
                    @{Path=$projectConfig; Text=@('[env]', 'RUSTC = "/alternate/compiler"')}
                    @{Path=$projectConfig; Text=@('[env]', 'RUSTC = { value = "/alternate/compiler", force = true }')}
                )
                foreach ($configDrift in $configDrifts) {
                    Set-Content -LiteralPath $configDrift.Path -Value $configDrift.Text
                    Assert-ExpectedFailure { Assert-AudioLibCargoCompilerPolicy } 'Cargo compiler configuration'
                    Remove-Item -LiteralPath $configDrift.Path
                }
                Set-Content -LiteralPath $projectConfig -Value 'include = ["compiler.toml"]'
                Set-Content -LiteralPath $includeConfig -Value '[build]', 'jobs = 1'
                Assert-AudioLibCargoCompilerPolicy
                Set-Content -LiteralPath $includeConfig -Value '[build]', 'rustc-wrapper = "/alternate/wrapper"'
                Assert-ExpectedFailure { Assert-AudioLibCargoCompilerPolicy } 'Cargo compiler configuration'
            }
        } finally { Pop-Location }
    } finally { $env:CARGO_HOME = $priorCargoHome }

    # Exercise the real supervisor and stage runner against the shared synthetic cache.
    foreach ($fileName in 'release-pipeline.ps1','release-stage.ps1') {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $fileName) -Destination $tools -Force
    }
    $planDirectory = Join-Path $tools 'release-plans'
    $null = New-Item -ItemType Directory -Path $planDirectory
    Set-Content -LiteralPath (Join-Path $planDirectory 'server-unix.json') -Value '{"schema_version":1,"name":"amd64-interruption-test","host":"any","require_tag":true,"stages":[{"id":"build","script":"tools/build-server-release.ps1","parameters":{"Tag":"${Tag}"}},{"id":"accept","needs":["build"],"script":"tools/synthetic-accept.ps1","parameters":{"Tag":"${Tag}","ReportPath":"${RunDirectory}/server-validation.json"},"outputs":["${RunDirectory}/server-validation.json"]}]}'
    Set-Content -LiteralPath (Join-Path $source '.gitignore') -Value '/.rust-validation/','/dist/'
    Set-Content -LiteralPath (Join-Path $tools 'build-server-release.ps1') -Value @'
param([string]$Tag)
$ErrorActionPreference = 'Stop'
$source = Split-Path -Parent $PSScriptRoot
$target = Join-Path (Split-Path -Parent $source) 'cache/target-linux-amd64'
if ($env:CARGO_TARGET_DIR -cne $target -or $env:CARGO_BUILD_BUILD_DIR -cne $target) {
    throw 'The synthetic stage was routed outside the registered target.'
}
$compiler = Join-Path (Split-Path -Parent $source) 'synthetic-rustc.ps1'
if ($env:RUSTC -cne $compiler -or $env:RUSTC_WRAPPER -cne '' -or $env:RUSTC_WORKSPACE_WRAPPER -cne '') {
    throw 'The synthetic stage did not inherit the approved compiler and empty wrapper selections.'
}
$control = Join-Path $source '.rust-validation'
$started = Join-Path $control "$Tag.started"
[IO.File]::WriteAllText((Join-Path $target "$Tag.mock-stage"), "$PID")
[IO.File]::WriteAllText($started + '.tmp', "$PID")
[IO.File]::Move($started + '.tmp', $started, $true)
if ($Tag -ceq 'v1.2.6') {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (!(Test-Path -LiteralPath (Join-Path $control 'release-first-stage'))) {
        if ($timer.Elapsed.TotalSeconds -ge 60) { throw 'Timed out waiting to release the synthetic stage.' }
        Start-Sleep -Milliseconds 50
    }
}
'@
    Set-Content -LiteralPath (Join-Path $tools 'clean-build-artifacts.ps1') -Value @'
param($Action, $Mode, $MaxGiB, $Root, $TargetDirectory)
if ($Action -cne 'Run' -or $Mode -cne 'Intermediate' -or $MaxGiB -ne 8 -or $TargetDirectory -cne $env:CARGO_TARGET_DIR) {
    throw 'Cleanup was not routed to the registered test target and budget.'
}
$control = Join-Path $Root '.rust-validation'
if (Test-Path -LiteralPath (Join-Path $control 'block-cleanup')) { exit 1 }
@{schema_version=1;action='Run';mode='Intermediate';status='passed';ownership='registered';target=$TargetDirectory;
    max_gib=$MaxGiB;remaining_bytes=77;budget_met=$true} | ConvertTo-Json -Compress
exit 0
'@
    & git -C $source -c core.autocrlf=false add --all
    if ($LASTEXITCODE -ne 0) { throw 'Could not stage the interruption fixture.' }
    & git -C $source -c user.name=AudioLib -c user.email=fixture@example.invalid -c commit.gpgSign=false commit --quiet -m 'Synthetic release fixture'
    if ($LASTEXITCODE -ne 0) { throw 'Could not commit the interruption fixture.' }
    foreach ($tag in 'v1.2.6','v1.2.7') {
        & git -C $source -c tag.gpgSign=false tag $tag
        if ($LASTEXITCODE -ne 0) { throw 'Could not tag the interruption fixture.' }
    }

    $driver = Join-Path $fixture 'supervisor.ps1'
    Set-Content -LiteralPath $driver -Value @'
param([string]$Source, [string]$Cache, [string]$Baseline)
$ErrorActionPreference = 'Stop'
function uname {
    if ($args[0] -ceq '-s') { 'Linux' } else { 'x86_64' }
}
function rustc {
    $global:LASTEXITCODE = 0
    'rustc 1.97.1'
    'binary: rustc'
    'release: 1.97.1'
    'host: x86_64-unknown-linux-gnu'
}
function cargo {
    $global:LASTEXITCODE = 0
    if ($args.Count -eq 1 -and $args[0] -ceq '--version') { 'cargo 1.97.1 (cccccccc 2026-06-30)' }
    elseif ($args -ccontains 'locate-project' -and $args -ccontains '--offline') { Join-Path $Source 'Cargo.toml' }
    else { throw 'Unexpected Cargo invocation in supervisor.' }
}
function rustup {
    $global:LASTEXITCODE = 0
    if (($args -join ' ') -ceq 'show active-toolchain') { '1.97.1-x86_64-unknown-linux-gnu (directory override)'; return }
    if (($args -join ' ') -cnotin @('which rustc','which --toolchain 1.97.1-x86_64-unknown-linux-gnu rustc')) {
        throw 'Unexpected rustup invocation in supervisor.'
    }
    Join-Path (Split-Path -Parent $Source) 'synthetic-rustc.ps1'
}
& (Join-Path $Source 'tools/release-linux-amd64.ps1') -Action Run -DeferCleanup -Tag v1.2.6 -CacheRoot $Cache -ExpectedHostName ([Environment]::MachineName) -BaselineReceipt $Baseline
exit $LASTEXITCODE
'@
    $control = Join-Path $source '.rust-validation'
    $null = New-Item -ItemType Directory -Path $control -Force
    $firstStarted = Join-Path $control 'v1.2.6.started'
    $secondStarted = Join-Path $control 'v1.2.7.started'
    $secondRun = Join-Path $control 'release-pipeline/v1.2.7/linux-x64-server'
    $releaseFirst = Join-Path $control 'release-first-stage'
    $start = [Diagnostics.ProcessStartInfo]::new((Join-Path $PSHOME $(if ($IsWindows) { 'pwsh.exe' } else { 'pwsh' })))
    $start.WorkingDirectory = $source
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in '-NoProfile','-File',$driver,'-Source',$source,'-Cache',$cache,'-Baseline',$baseline) { $start.ArgumentList.Add($argument) }
    $supervisor = [Diagnostics.Process]::Start($start)
    $firstStage = $null
    try {
        $supervisorOutput = $supervisor.StandardOutput.ReadToEndAsync()
        $supervisorError = $supervisor.StandardError.ReadToEndAsync()
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path -LiteralPath $firstStarted)) {
            if ($supervisor.HasExited) {
                throw "Synthetic supervisor exited before its stage started. $($supervisorOutput.Result) $($supervisorError.Result)"
            }
            if ($timer.Elapsed.TotalSeconds -ge 30) { throw 'Timed out waiting for the first synthetic tag.' }
            Start-Sleep -Milliseconds 50
        }
        $firstStage = [Diagnostics.Process]::GetProcessById([int][IO.File]::ReadAllText($firstStarted))
        if ($firstStage.Id -eq $supervisor.Id -or $firstStage.HasExited -or
            [IO.File]::ReadAllText((Join-Path $target 'v1.2.6.mock-stage')) -cne "$($firstStage.Id)") {
            throw 'Expected a live child stage using the shared target.'
        }
        $supervisor.Kill()
        if (!$supervisor.WaitForExit(5000) -or $firstStage.HasExited) { throw 'Expected only the supervisor to exit.' }

        Assert-ExpectedFailure { & $route -Action Run -Tag v1.2.7 -CacheRoot $cache -ExpectedHostName $hostName } 'A previous Linux AMD64 release stage is still active'
        if ((Test-Path -LiteralPath $secondRun) -or (Test-Path -LiteralPath $secondStarted) -or $firstStage.HasExited) {
            throw 'The new tag entered the pipeline before the old child exited.'
        }

        [IO.File]::WriteAllText($releaseFirst, '')
        if (!$firstStage.WaitForExit(5000)) { throw 'Could not release the first synthetic stage.' }
        $retry = & $route -Action Run -DeferCleanup -Tag v1.2.7 -CacheRoot $cache -ExpectedHostName $hostName -BaselineReceipt $baseline
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $secondStarted)) {
            throw "The new synthetic tag did not run after the old stage exited. $retry"
        }
        $handoffDirectory = Join-Path $secondRun 'native-handoff'
        $handoffPath = Join-Path $handoffDirectory 'amd64-native-handoff.json'
        $cleanupPath = Join-Path $secondRun 'amd64-cache-cleanup.json'
        $handoff = Get-Content -LiteralPath $handoffPath -Raw | ConvertFrom-Json -AsHashtable
        if ($handoff.status -cne 'native-accepted' -or (Test-Path -LiteralPath $cleanupPath) -or
            (Test-Path -LiteralPath (Join-Path $secondRun 'amd64-build-inputs.json'))) {
            throw 'Deferred handoff must not claim a completed cleanup or replace the full-run baseline.'
        }

        # Consume the four Docker arguments entirely from the immutable handoff
        # while dist/latest is temporarily unavailable to a host consumer.
        $latest = Join-Path $source 'dist/latest'
        $parkedLatest = Join-Path $source 'dist/parked-latest'
        [IO.Directory]::Move($latest,$parkedLatest)
        try {
            $handoffFiles = [ordered]@{
                ($handoff.archive)=$handoff.archive_sha256; ($handoff.archive + '.sha256')=$handoff.checksum_sha256
                ($handoff.package_report)=$handoff.package_report_sha256; ($handoff.acceptance)=$handoff.acceptance_sha256
            }
            foreach ($name in $handoffFiles.Keys) {
                if ((Get-FileHash -LiteralPath (Join-Path $handoffDirectory $name)).Hash -ine $handoffFiles[$name]) {
                    throw 'The host consumer cannot verify the archive, checksum and both proof files from the handoff.'
                }
            }
        } finally { [IO.Directory]::Move($parkedLatest,$latest) }

        $finishArgs = @{Action='Run';Tag='v1.2.7';CacheRoot=$cache;ExpectedHostName=$hostName;BaselineReceipt=$baseline}
        $blockCleanup = Join-Path $control 'block-cleanup'
        [IO.File]::WriteAllText($blockCleanup,'')
        try {
            Assert-ExpectedFailure { & $route @finishArgs } 'Stage build-cache-cleanup failed'
            if ((Test-Path -LiteralPath $cleanupPath) -or !(Test-Path -LiteralPath $handoffPath)) {
                throw 'A failed cleanup released the final gate or discarded the early native handoff.'
            }
        } finally { [IO.File]::Delete($blockCleanup) }

        $null = & $route @finishArgs
        if ($LASTEXITCODE -ne 0) { throw 'The AMD64 cleanup retry failed.' }
        $stateFile = Join-Path $secondRun 'state.json'
        $state = Get-Content -LiteralPath $stateFile -Raw | ConvertFrom-Json -AsHashtable
        $cleanup = Get-Content -LiteralPath $cleanupPath -Raw | ConvertFrom-Json -AsHashtable
        if ($state.stages.build.status -cne 'reused' -or $state.stages.accept.status -cne 'reused' -or
            $cleanup.status -cne 'passed' -or !$cleanup.budget_met -or
            $cleanup.cleanup_stage_status -cne 'passed' -or $cleanup.archive_sha256 -cne $handoff.archive_sha256 -or
            $cleanup.cache_budget_gib -ne 8 -or $cleanup.cache_remaining_bytes -ne 77) {
            throw 'Completing cleanup did not reuse the native receipts and publish an archive-bound cleanup proof.'
        }
        $null = & $route @finishArgs
        $again = Get-Content -LiteralPath $cleanupPath -Raw | ConvertFrom-Json -AsHashtable
        if ($LASTEXITCODE -ne 0 -or $again.cleanup_stage_status -cne 'reused') {
            throw 'Unchanged AMD64 completion repeated an already verified cleanup.'
        }

        # Another label can use the target before an older deferred label
        # finishes. Its previous cleanup may be cached, but it is now stale.
        $otherRun = & $route -Action Run -DeferCleanup -Tag v1.2.6 -CacheRoot $cache -ExpectedHostName $hostName -BaselineReceipt $baseline
        if ($LASTEXITCODE -ne 0) { throw "The other tag did not use the shared fixture target. $otherRun" }
        $null = & $route @finishArgs
        $fresh = Get-Content -LiteralPath $cleanupPath -Raw | ConvertFrom-Json -AsHashtable
        if ($LASTEXITCODE -ne 0 -or $fresh.cleanup_stage_status -cne 'passed') {
            throw 'An older AMD64 run accepted a stale cleanup after another tag used the target.'
        }
    } finally {
        [IO.File]::WriteAllText($releaseFirst, '')
        if (!$supervisor.HasExited) { $supervisor.Kill(); $null = $supervisor.WaitForExit(5000) }
        $supervisor.Dispose()
        if ($firstStage) { $null = $firstStage.WaitForExit(5000); $firstStage.Dispose() }
    }
    'Linux AMD64 persistent release lane mock tests passed (compiler policy, input drift, empty registered target, early immutable handoff, final cleanup retry and cross-tag lease).'
} finally {
    foreach ($name in $savedEnvironment.Keys) {
        $value = $savedEnvironment[$name]
        if ($null -eq $value) { $value = [NullString]::Value }
        [Environment]::SetEnvironmentVariable($name, $value)
    }
    $absolute = [IO.Path]::GetFullPath($fixture)
    if (!$absolute.StartsWith((Join-Path $tempParent 'AudioLibLinuxReleaseTest-'),[StringComparison]::Ordinal) -or
        (Get-Item -LiteralPath $absolute -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Refusing mock cleanup outside the owned temporary directory.'
    }
    Remove-Item -LiteralPath $absolute -Recurse -Force
}
