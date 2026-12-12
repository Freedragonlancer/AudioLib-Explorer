# tools/test-server-docker.ps1
# Offline regression tests for archive readers, proof gates and container lifecycle.
# Creates only synthetic files below .rust-validation; never invokes a Docker daemon.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($PSVersionTable.PSVersion -lt [version]'7.3') { throw 'Docker boundary tests require PowerShell 7.3 or newer.' }
Add-Type -AssemblyName System.Formats.Tar
$taskRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$root = Join-Path $taskRoot ('.rust-validation/server-docker-boundaries/' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root -Force
$Tag = 'v0.8.4'; $fullVersion = '0.8.4'; $passed = 0
. (Join-Path $PSScriptRoot 'dependency-licenses.ps1')
. (Join-Path $PSScriptRoot 'server-package-layout.ps1')
. (Join-Path $PSScriptRoot 'server-docker-cleanup-space.ps1')
$publicFiles = @(Get-ServerPublicDocuments)
$target = 'x86_64-unknown-linux-gnu'
$fixtureSource = Join-Path $root 'license-source'
$null = New-Item -ItemType Directory -Path $fixtureSource
[IO.File]::WriteAllText((Join-Path $fixtureSource 'LICENSE'),'synthetic public license')
$fixturePackages = @('audiolib-server','audiolib-db','fixture') | ForEach-Object {
    [pscustomobject]@{ name=$_; version='1.0.0'; license='GPL-3.0-only'; repository=$null; source=$null; license_file=$null; manifest_path=(Join-Path $fixtureSource ($_.ToString()+'.toml')) }
}
$fixtureGraph = @{roots=@('audiolib-server','audiolib-db');target=$target;features=@();no_default_features=$true;packages=@($fixturePackages)}
function Import-TestFunctions([string]$File, [string[]]$Names) {
    # Import function ASTs without executing the tool's packaging/runtime entry point.
    $tokens = $null; $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile($File, [ref]$tokens, [ref]$errors)
    if ($errors.Count) { throw 'Docker tool has a PowerShell syntax error.' }
    foreach ($name in $Names) {
        $node = $ast.Find({ param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name }, $true)
        if ($null -eq $node) { throw 'Archive test function is unavailable.' }
        Invoke-Expression ($node.Extent.Text -replace ('^function ' + [regex]::Escape($name)), ('function script:' + $name))
    }
}
function Write-Tar([string]$Path, [Collections.IDictionary]$Files, [string]$Extra = '', [switch]$Raw) {
    $file = [IO.File]::Create($Path)
    $destination = if ($Raw) { $file } else { [IO.Compression.GZipStream]::new($file,[IO.Compression.CompressionLevel]::Optimal) }
    $writer = [Formats.Tar.TarWriter]::new($destination)
    try {
        foreach ($pair in $Files.GetEnumerator()) {
            $entry = [Formats.Tar.PaxTarEntry]::new([Formats.Tar.TarEntryType]::RegularFile,$pair.Key)
            $entry.Mode = [IO.UnixFileMode]$(if ($pair.Key -in @('audiolib-server','audiolib-migrate','server/deploy/redeploy-server.sh')) { 493 } else { 420 })
            if ($Extra -ceq 'bad-mode' -and $pair.Key -ceq 'audiolib-server') { $entry.Mode = [IO.UnixFileMode]420 }
            if ($Extra -ceq 'migrator-mode' -and $pair.Key -ceq 'audiolib-migrate') { $entry.Mode = [IO.UnixFileMode]420 }
            $entryBytes = if ($pair.Value -is [array]) { [byte[]]$pair.Value } else { [Text.Encoding]::UTF8.GetBytes($pair.Value) }
            $memory = [IO.MemoryStream]::new([byte[]]$entryBytes)
            $entry.DataStream = $memory; $writer.WriteEntry($entry); $memory.Dispose()
        }
        if ($Extra -in @('symlink','hardlink')) {
            $kind = if ($Extra -ceq 'symlink') { [Formats.Tar.TarEntryType]::SymbolicLink } else { [Formats.Tar.TarEntryType]::HardLink }
            $entry = [Formats.Tar.PaxTarEntry]::new($kind,'licenses/fixture-1.0.0/link')
            $entry.LinkName = '/etc/passwd'; $writer.WriteEntry($entry)
        }
        if ($Extra -ceq 'empty-private-dir') {
            $entry = [Formats.Tar.PaxTarEntry]::new([Formats.Tar.TarEntryType]::Directory,'private')
            $entry.Mode = [IO.UnixFileMode]493; $writer.WriteEntry($entry)
        }
        if ($Extra -ceq 'duplicate') {
            $entry = [Formats.Tar.PaxTarEntry]::new([Formats.Tar.TarEntryType]::RegularFile,'manifest.json')
            $memory = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes('[]'))
            $entry.DataStream=$memory; $writer.WriteEntry($entry); $memory.Dispose()
        }
        if ($Extra -ceq 'case-collision') {
            $entry = [Formats.Tar.PaxTarEntry]::new([Formats.Tar.TarEntryType]::RegularFile,'license')
            $entry.Mode = [IO.UnixFileMode]420
            $memory = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes('collision'))
            $entry.DataStream=$memory; $writer.WriteEntry($entry); $memory.Dispose()
        }
    } finally { $writer.Dispose(); $destination.Dispose(); $file.Dispose() }
}
Import-TestFunctions (Join-Path $PSScriptRoot 'package-server-docker.ps1') @('Assert-Unlinked','Read-Json','Get-Hash','Assert-Relative','Expand-PublicPayload')
foreach ($case in @('valid','private-file','traversal','windows-traversal','case-collision','unknown-license','private-license','wrong-marker','bad-mode','symlink','hardlink','empty-private-dir','binary-hash','migrator-hash','missing-migrator','migrator-mode','notice-hash')) {
    $caseRoot = Join-Path $root ('native-' + $case)
    $null = New-Item -ItemType Directory -Path $caseRoot
    $payload = Join-Path $caseRoot 'payload'; $ServerArchive = Join-Path $caseRoot 'native.tar.gz'
    $files = [ordered]@{}
    foreach ($name in $publicFiles) { $files[$name] = 'public fixture' }
    $files['audiolib-server'] = 'synthetic binary'; $files['audiolib-migrate'] = 'synthetic migrator'; $files['update-version.txt'] = $fullVersion; $files['update-channel.txt'] = 'stable'
    $licensePayload = Join-Path $caseRoot 'license-payload'
    $null = New-Item -ItemType Directory -Path $licensePayload
    foreach($binary in @('audiolib-server','audiolib-migrate')) { [IO.File]::WriteAllText((Join-Path $licensePayload $binary),$files[$binary]) }
    $null = Write-AudioLibLicenseBundle -Graph $fixtureGraph -Root $fixtureSource -PayloadRoot $licensePayload -Artifacts @{'audiolib-server'=(Join-Path $licensePayload 'audiolib-server');'audiolib-migrate'=(Join-Path $licensePayload 'audiolib-migrate')}
    foreach($file in (Get-ChildItem -LiteralPath (Join-Path $licensePayload 'licenses') -Recurse -File)) { $files[[IO.Path]::GetRelativePath($licensePayload,$file.FullName).Replace('\','/')] = [IO.File]::ReadAllBytes($file.FullName) }
    switch ($case) {
        'unknown-license' { $files['licenses/unknown-1.0.0/LICENSE'] = 'unknown' }
        'private-license' { $files['licenses/fixture-1.0.0/local.db'] = 'private' }
        'private-file' { $files['library.db'] = 'private' }
        'traversal' { $files['../escape'] = 'escape' }
        'windows-traversal' { $files['licenses/fixture-1.0.0/.. /.. /escape'] = 'escape' }
        'wrong-marker' { $files['update-version.txt'] = '0.8.3' }
        'missing-migrator' { $files.Remove('audiolib-migrate') }
        'notice-hash' { $files['licenses/fixture-1.0.0/LICENSE'] = 'tampered license' }
    }
    Write-Tar $ServerArchive $files $case
    $report = @{ binary_sha256=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes('synthetic binary'))); migrator_sha256=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes('synthetic migrator'))) }
    if ($case -ceq 'binary-hash') { $report.binary_sha256 = '0' * 64 }
    if ($case -ceq 'migrator-hash') { $report.migrator_sha256 = '0' * 64 }
    $caught = $null
    try { Expand-PublicPayload } catch { $caught = $_.Exception.Message }
    $expectedFailure = switch ($case) {
        'private-file' { 'Non-public file' }
        { $_ -in @('traversal','windows-traversal') } { 'Unsafe archive path' }
        'case-collision' { 'case-colliding' }
        { $_ -in @('unknown-license','private-license') } { 'Unexpected/private file' }
        { $_ -in @('wrong-marker','binary-hash','migrator-hash') } { 'identity mismatch' }
        { $_ -in @('bad-mode','migrator-mode') } { 'file mode mismatch' }
        'missing-migrator' { 'Required public package file is missing' }
        'notice-hash' { 'License notice identity mismatch' }
        { $_ -in @('symlink','hardlink') } { 'Links and special' }
        'empty-private-dir' { 'empty/non-public' }
        default { '' }
    }
    if (($case -ceq 'valid' -and $caught) -or ($case -cne 'valid' -and (!$caught -or $caught -notmatch $expectedFailure))) { throw "Native payload boundary failed: $case ($caught)" }
    $passed++; Write-Host "PASS native payload: $case"
}
$imageConfig = '{"architecture":"amd64","os":"linux","config":{"User":"10001:10001"}}'
$imageHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($imageConfig))).ToLowerInvariant()
$imageId = 'sha256:' + $imageHash; $expectedTag = 'audiolib-server:0.8.4-linux-amd64'
foreach ($reader in @('package-server-docker.ps1','validate-server-docker.ps1')) {
    Import-TestFunctions (Join-Path $PSScriptRoot $reader) @('Assert-DockerSaveArchive')
    foreach ($case in @('valid','foreign-tag','extra-tag','extra-image','config-hash','oci-foreign-tag','oci-index','symlink','traversal','duplicate')) {
        $archive = Join-Path $root ($reader + '-' + $case + '.tar.gz')
        $manifest = @(@{ Config=($imageHash + '.json'); RepoTags=@($expectedTag); Layers=@() })
        if ($case -ceq 'foreign-tag') { $manifest[0].RepoTags = @('foreign:existing') }
        if ($case -ceq 'extra-tag') { $manifest[0].RepoTags += 'foreign:existing' }
        if ($case -ceq 'extra-image') { $manifest += @{ Config=($imageHash + '.json'); RepoTags=@('foreign:existing'); Layers=@() } }
        $files = [ordered]@{ 'manifest.json'=ConvertTo-Json -InputObject $manifest -Depth 6 -Compress }
        $files[$imageHash + '.json'] = if ($case -ceq 'config-hash') { '{}' } else { $imageConfig }
        if ($case -ceq 'oci-foreign-tag') {
            $files['oci-layout'] = '{"imageLayoutVersion":"1.0.0"}'
            $files['index.json'] = '{"schemaVersion":2,"manifests":[{"annotations":{"io.containerd.image.name":"foreign:existing"}}]}'
        }
        if ($case -ceq 'oci-index') { $files['index.json']='{"schemaVersion":2,"manifests":[]}' }
        if ($case -ceq 'traversal') { $files['../escape']='escape' }
        Write-Tar $archive $files $case
        $caught = $null
        try { Assert-DockerSaveArchive $archive $imageId $expectedTag } catch { $caught=$_.Exception.Message }
        if (($case -ceq 'valid' -and $caught) -or ($case -cne 'valid' -and !$caught)) { throw "Docker archive boundary failed: $reader/$case ($caught)" }
        $passed++; Write-Host "PASS $reader saved image: $case"
    }
}
# Modern producer saves are reconstructed into a closed legacy archive. Exercise
# the actual normalizer with uncompressed/gzip layers and hidden OCI metadata.
Import-TestFunctions (Join-Path $PSScriptRoot 'package-server-docker.ps1') @('Export-LegacyDockerSave','Assert-Relative','Assert-DockerSaveArchive')
$innerLayer = Join-Path $root 'synthetic-layer.tar'
Write-Tar $innerLayer ([ordered]@{'etc/public-fixture'='public synthetic layer'}) -Raw
$layerBytes = [IO.File]::ReadAllBytes($innerLayer)
$diffId = 'sha256:' + [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($layerBytes)).ToLowerInvariant()
$positive = @('hybrid','gzip-layer','shared-layer','shared-gzip-layer')
$shared = @('shared-layer','shared-gzip-layer','shared-layer-conflicting-diffid')
$invalidDiffId = 'sha256:'+('0'*64)
foreach ($case in $positive + @('foreign-legacy-tag','extra-legacy-image','config-digest','layer-diffid','missing-layer','symlink','shared-layer-conflicting-diffid','duplicate','traversal','unsafe-layer-reference')) {
    $diffIds = @(if ($case -ceq 'layer-diffid') { $invalidDiffId } else { $diffId })
    if ($case -in $shared) {
        $diffIds += if ($case -ceq 'shared-layer-conflicting-diffid') { $invalidDiffId } else { $diffId }
    }
    $config = @{architecture='amd64';os='linux';rootfs=@{type='layers';diff_ids=$diffIds}}
    $configBytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject $config -Depth 5 -Compress))
    $configId = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($configBytes)).ToLowerInvariant()
    $configName='blobs/sha256/'+$configId; $layerName='blobs/sha256/'+$diffId.Substring(7)
    $manifest=@(@{Config=$configName;RepoTags=@($expectedTag);Layers=@($layerName)})
    if ($case -ceq 'foreign-legacy-tag') { $manifest[0].RepoTags=@('foreign:existing') }
    if ($case -ceq 'extra-legacy-image') { $manifest+=@{Config=$configName;RepoTags=@('foreign:existing');Layers=@($layerName)} }
    if ($case -in $shared) { $manifest[0].Layers += $layerName }
    if ($case -ceq 'unsafe-layer-reference') { $manifest[0].Layers[0] = '../escape' }
    $files=[ordered]@{'manifest.json'=ConvertTo-Json -InputObject $manifest -Depth 5 -Compress; 'oci-layout'='{"imageLayoutVersion":"1.0.0"}';'index.json'='{"schemaVersion":2,"manifests":[{"annotations":{"io.containerd.image.name":"foreign:existing"}}]}';'repositories'='{"foreign":{"existing":"hidden"}}'}
    $files[$configName] = if ($case -ceq 'config-digest') { [Text.Encoding]::UTF8.GetBytes('{}') } else { $configBytes }
    $files['blobs/sha256/'+('c'*64)]='private unreferenced build metadata'
    if ($case -cne 'missing-layer') { $files[$layerName]=$layerBytes }
    if ($case -ceq 'traversal') { $files['../escape']='escape' }
    if ($case -in @('gzip-layer','shared-gzip-layer')) {
        $memory=[IO.MemoryStream]::new();$gzip=[IO.Compression.GZipStream]::new($memory,[IO.Compression.CompressionLevel]::Optimal,$true)
        try{$gzip.Write($layerBytes)}finally{$gzip.Dispose()}
        $files[$layerName]=$memory.ToArray();$memory.Dispose()
    }
    $raw=Join-Path $root ('producer-'+$case+'.tar');$normalized=Join-Path $root ('normalized-'+$case+'.tar')
    Write-Tar $raw $files $case -Raw
    $caught=$null
    try{Export-LegacyDockerSave $raw $normalized ('sha256:'+$configId) $expectedTag}catch{$caught=$_.Exception.Message}
    if ($case -in $positive) {
        if ($caught) { throw "Producer normalization failed: $case ($caught)" }
        Assert-DockerSaveArchive $normalized ('sha256:'+$configId) $expectedTag -Uncompressed
        $expectedLayers = @('layers/0000.tar')
        if ($case -in $shared) { $expectedLayers += 'layers/0001.tar' }
        $expectedNames = @('manifest.json',($configId+'.json')) + $expectedLayers
        $expectedBlobHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([byte[]]$files[$layerName]))
        $file = [IO.File]::OpenRead($normalized)
        $reader = [Formats.Tar.TarReader]::new($file)
        $names = @()
        try {
            while ($null -ne ($entry = $reader.GetNextEntry())) {
                if ([string]$entry.EntryType -ceq 'GlobalExtendedAttributes') { continue }
                $names += $entry.Name
                if ($entry.Name -ceq 'manifest.json') {
                    $json = [IO.StreamReader]::new($entry.DataStream,[Text.Encoding]::UTF8,$false,4096,$true)
                    try { $normalizedManifest = ConvertFrom-Json -InputObject $json.ReadToEnd() -NoEnumerate } finally { $json.Dispose() }
                    if (($normalizedManifest[0].Layers -join ',') -cne ($expectedLayers -join ',')) { throw 'Normalization changed the ordered layer positions.' }
                }
                if ($entry.Name -cin $expectedLayers) {
                    $blobHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($entry.DataStream))
                    if ($blobHash -cne $expectedBlobHash) { throw "Normalization changed the layer bytes for $($entry.Name)." }
                }
            }
        } finally { $reader.Dispose(); $file.Dispose() }
        if ($names.Count -ne $expectedNames.Count -or @($names | Where-Object { $_ -cnotin $expectedNames }).Count) {
            throw 'Normalization exported an unreferenced/private image entry.'
        }
    } elseif (!$caught -or ($case -ceq 'shared-layer-conflicting-diffid' -and $caught -cnotmatch 'conflicting DiffIDs')) {
        throw "Unsafe producer archive was normalized or rejected for the wrong reason: $case ($caught)"
    }
    $passed++;Write-Host "PASS closed producer normalization: $case"
}
# Invoke the real packaging entry point for proof/checksum failures, with a sentinel
# Docker command that makes any accidental daemon call a test failure.
$sentinel = Join-Path $root 'docker-invoked'; $dockerStub = Join-Path $root 'docker-must-not-run.ps1'
$escapedSentinel = $sentinel.Replace("'", "''")
Set-Content -LiteralPath $dockerStub -Value "[IO.File]::WriteAllText('$escapedSentinel','unexpected'); throw 'Docker must not run in offline boundary tests.'" -Encoding utf8NoBOM
$archive = Join-Path $root 'AudioLibServer-v0.8.4-linux-x64.tar.gz'
Copy-Item -LiteralPath (Join-Path $root 'native-valid/native.tar.gz') -Destination $archive
$hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
$commit = 'a' * 40
foreach ($case in @('checksum','unaccepted','target','commit','runtime-proof')) {
    $proof = [ordered]@{ success=$true;tag=$Tag;version='0.8.4';commit=$commit;target='x86_64-unknown-linux-gnu';archive_sha256=$hash;binary_sha256=('b'*64); checks=@{version=$true;allowlist=$true;unlinked_paths=$true;privacy=$true;archive_contents=$true;executable_mode=$true} }
    $runtime = [ordered]@{ success=$true;tag=$Tag;version='0.8.4';commit=$commit;target='x86_64-unknown-linux-gnu';archive_sha256=$hash;binary_sha256=('b'*64);checks=@('owned migrator status/start/status/rollback/status 8/9/8') }
    foreach($item in @($proof,$runtime)) { $item.migrator_sha256='d'*64; foreach($pair in @{layout_revision=2;automatic_upgrade_compatible=$false;manual_bootstrap_required=$true;minimum_updater_version='0.9.0';old_updater_policy='refused'}.GetEnumerator()){$item[$pair.Key]=$pair.Value} }
    Set-Content -LiteralPath ($archive + '.sha256') -Value ($hash + '  ' + [IO.Path]::GetFileName($archive)) -Encoding utf8NoBOM
    switch ($case) {
        'checksum' { Set-Content -LiteralPath ($archive + '.sha256') -Value (('0'*64) + '  ' + [IO.Path]::GetFileName($archive)) -Encoding utf8NoBOM }
        'unaccepted' { $proof.success=$false }
        'target' { $proof.target='aarch64-unknown-linux-gnu' }
        'commit' { $proof.commit='c'*40 }
        'runtime-proof' { $runtime.success=$false }
    }
    $reportPath=Join-Path $root 'native-report.json'; $runtimePath=Join-Path $root 'native-runtime.json'
    $proof | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $reportPath -Encoding utf8NoBOM
    $runtime | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $runtimePath -Encoding utf8NoBOM
    $caught=$null
    try { & (Join-Path $PSScriptRoot 'package-server-docker.ps1') -Tag $Tag -ExpectedCommit $commit -Platform linux/amd64 -ServerArchive $archive -ServerReport $reportPath -ServerValidation $runtimePath -OutputDirectory (Join-Path $root 'output') -DockerCommand $dockerStub } catch { $caught=$_.Exception.Message }
    if (!$caught -or (Test-Path -LiteralPath $sentinel) -or $caught -notmatch 'checksum mismatch|acceptance proof identity mismatch') { throw "Pre-Docker proof rejection failed: $case ($caught)" }
    $passed++; Write-Host "PASS pre-Docker proof: $case"
}
# Drive the normal packaging entry point with the accepted synthetic native
# archive, a synthetic docker-save stream and a daemon substitute.
$packCommit = & git -C $taskRoot rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $packCommit -cnotmatch '^[a-f0-9]{40}$') { throw 'Could not identify the package test checkout.' }
$packNativeArchive = $archive
$packNativeProof = [ordered]@{
    success=$true; tag=$Tag; version=$fullVersion; commit=$packCommit; target=$target; archive_sha256=(Get-Hash $archive)
    binary_sha256=(Get-Hash (Join-Path $root 'native-valid/payload/audiolib-server'))
    migrator_sha256=(Get-Hash (Join-Path $root 'native-valid/payload/audiolib-migrate'))
    layout_revision=2; automatic_upgrade_compatible=$false; manual_bootstrap_required=$true
    minimum_updater_version='0.9.0'; old_updater_policy='refused'
}
$packRuntimeProof = [ordered]@{}
foreach ($key in $packNativeProof.Keys) { $packRuntimeProof[$key] = $packNativeProof[$key] }
$packRuntimeProof.checks = @('owned migrator status/start/status/rollback/status 8/9/8')
$packNativeProof.checks = @{version=$true;allowlist=$true;unlinked_paths=$true;privacy=$true;archive_contents=$true;executable_mode=$true}
$packNativeProof | ConvertTo-Json | Set-Content -LiteralPath $reportPath -Encoding utf8NoBOM
$packRuntimeProof | ConvertTo-Json | Set-Content -LiteralPath $runtimePath -Encoding utf8NoBOM
Set-Content -LiteralPath ($archive + '.sha256') -Value ($packNativeProof.archive_sha256 + '  ' + [IO.Path]::GetFileName($archive)) -Encoding utf8NoBOM

$packConfig = ConvertTo-Json -InputObject @{architecture='amd64';os='linux';rootfs=@{type='layers';diff_ids=@($diffId)}} -Depth 5 -Compress
$packConfigHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($packConfig))).ToLowerInvariant()
$packImageId = 'sha256:' + $packConfigHash
$packManifest = @(@{Config=($packConfigHash+'.json');RepoTags=@($expectedTag);Layers=@('test-layer.tar')})
$producerTar = Join-Path $root 'packaging-producer.tar'
$packEntries = [ordered]@{'manifest.json'=(ConvertTo-Json -InputObject $packManifest -Depth 5 -Compress);'test-layer.tar'=$layerBytes}
$packEntries[$packConfigHash+'.json'] = $packConfig
Write-Tar $producerTar $packEntries -Raw

function Invoke-FakePackagingDocker {
    $global:LASTEXITCODE = 0
    $operation = "$($args[0]) $($args[1])"
    switch ($operation) {
        'image inspect' {
            if ($args[-1] -cne $expectedTag) { break }
            if (!$packFake.imagePresent) { $global:LASTEXITCODE = 1; return }
            return ('"{0}"|"linux"|"amd64"|"10001:10001"|"{1}"|"{2}"|["/opt/audiolibserver/audiolib-server"]|disabled' -f $packImageId,$fullVersion,$packCommit)
        }
        'context inspect' {
            if ($args.Count -ne 4 -or $args[2] -cne '--format') { break }
            return 'ssh://synthetic-remote'
        }
        'buildx create' {
            if ($args.Count -ne 6 -or $args[2] -cne '--name' -or $args[3] -cnotmatch '^audiolib-release-[a-f0-9]{32}$' -or
                $args[4] -cne '--driver' -or $args[5] -cne 'docker-container' -or $packFake.builder) { break }
            $packFake.builder = $args[3]
            $packFake.buildx.Add('create')
            return $packFake.builder
        }
        'buildx build' {
            $builderOption = [array]::IndexOf($args,'--builder')
            $platformOption = [array]::IndexOf($args,'--platform')
            $tagOption = [array]::IndexOf($args,'--tag')
            $packFake.scratch = Split-Path -Parent $args[-1]
            if (!$packFake.builder -or $builderOption -lt 0 -or $args[$builderOption+1] -cne $packFake.builder -or
                $platformOption -lt 0 -or $args[$platformOption+1] -cne 'linux/amd64' -or
                $tagOption -lt 0 -or $args[$tagOption+1] -cne $expectedTag -or $args -cnotcontains '--load' -or
                $packFake.builder -cne ('audiolib-release-' + (Split-Path -Leaf $packFake.scratch))) { break }
            $packFake.buildx.Add('build')
            if ($packFake.case -ceq 'build-failure') { $global:LASTEXITCODE = 27; return 'simulated build failure' }
            $packFake.imagePresent = $true
            return 'simulated build'
        }
        'buildx rm' {
            if (!$packFake.builder -or $args.Count -ne 3 -or $args[-1] -cne $packFake.builder) { break }
            $packFake.buildx.Add('rm')
            if ($packFake.case -ceq 'cleanup-failure') { $global:LASTEXITCODE = 28; return 'simulated cleanup failure' }
            $packFake.builder = $null
            return
        }
        'run --rm' {
            if ($args -cnotcontains $packImageId -or $args -cnotcontains '/usr/bin/sha256sum') { break }
            $packFake.checkedBinaries.Add([IO.Path]::GetFileName($args[-1]))
            switch ($args[-1]) {
                '/opt/audiolibserver/audiolib-server' { return "$($packNativeProof.binary_sha256)  $($args[-1])" }
                '/opt/audiolibserver/audiolib-migrate' {
                    $hash = if ($packFake.case -ceq 'image-binary-mismatch') { '0' * 64 } else { $packNativeProof.migrator_sha256 }
                    return "$hash  $($args[-1])"
                }
            }
        }
        'save --output' {
            if ($args.Count -ne 4 -or $args[-1] -cne $expectedTag) { break }
            $packFake.scratch = Split-Path -Parent $args[2]
            if ((Split-Path -Leaf $args[2]) -cne 'image-original.tar' -or (Split-Path -Leaf $packFake.scratch) -cnotmatch '^[a-f0-9]{32}$') { break }
            $checkpointPath = Join-Path $packFake.scratch 'image-checkpoint.private.json'
            $packFake.checkpoint = Get-Content -LiteralPath $checkpointPath -Raw | ConvertFrom-Json -AsHashtable
            if (($packFake.checkedBinaries -join ',') -cne 'audiolib-server,audiolib-migrate' -or
                (Test-Path -LiteralPath ($checkpointPath + '.pending')) -or
                $packFake.checkpoint.status -cne 'image-verified' -or
                $packFake.checkpoint.image_id -cne $packImageId -or $packFake.checkpoint.image_tag -cne $expectedTag -or
                $packFake.checkpoint.tag -cne $Tag -or $packFake.checkpoint.commit -cne $packCommit -or
                $packFake.checkpoint.platform -cne 'linux/amd64' -or
                $packFake.checkpoint.native_archive_sha256 -cne $packNativeProof.archive_sha256 -or
                $packFake.checkpoint.binary_sha256 -cne $packNativeProof.binary_sha256 -or
                $packFake.checkpoint.migrator_sha256 -cne $packNativeProof.migrator_sha256) {
                throw 'Verified image checkpoint was not atomically recorded before export.'
            }
            if ($packFake.case -ceq 'export-failure') { $global:LASTEXITCODE = 29; return 'simulated export failure' }
            Copy-Item -LiteralPath $producerTar -Destination $args[2]
            return 'simulated export'
        }
    }
    $packFake.unexpected = $operation
    throw "Unexpected fake packaging Docker command: $operation"
}

$packageScratchBase = Join-Path $taskRoot '.rust-validation/server-docker-package'
$otherScratch = Join-Path $packageScratchBase ([guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $otherScratch -Force
$otherTar = Join-Path $otherScratch 'image-original.tar'
[IO.File]::WriteAllText($otherTar, 'independent attempt')
$packager = Join-Path $PSScriptRoot 'package-server-docker.ps1'
Import-TestFunctions $packager @('Remove-PackageScratch','Write-DockerPrivateReceipt','Write-CleanupSpace')
$ownedRoot = Join-Path $packageScratchBase ([guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $ownedRoot
$scopeError = $null
try { Remove-PackageScratch @($otherTar) } catch { $scopeError = $_.Exception.Message }
if ($scopeError -cnotmatch 'outside this packaging attempt' -or (Get-Content -LiteralPath $otherTar -Raw) -cne 'independent attempt') {
    throw 'Scratch cleanup did not reject a path in another packaging attempt.'
}
$passed++; Write-Host 'PASS Docker scratch cleanup: other attempt refused'

$volumeFree = ConvertFrom-MacDataVolumeDf '/dev/disk1s1 1600 1200 400 75% /System/Volumes/Data'
$diskAllocation = ConvertFrom-MacDockerDiskStat '1234 5678 16'
if ($volumeFree -ne 409600 -or $diskAllocation.allocated_bytes -ne 8192 -or
    $null -ne (ConvertFrom-MacDataVolumeDf '/dev/disk7 800 600 200 75% /Volumes/External') -or
    $null -ne (ConvertFrom-MacDockerDiskStat '1234 5678 invalid') -or
    $null -ne (Get-MacDockerDiskImage 'ssh://synthetic-remote')) {
    throw 'Mac storage probes did not use allocated blocks and the Data mount.'
}
$passed++; Write-Host 'PASS Mac cleanup storage units and unsupported endpoint'

$cleanupBefore = @{
    sampled_at_utc='2026-01-01T00:00:00Z'
    data_volume=@{device='1234'; available_bytes=$volumeFree}
    docker_disk=@{device='1234'; inode='5678'; backend='orbstack'; allocated_bytes=$diskAllocation.allocated_bytes}
}
$cleanupAfter = @{
    sampled_at_utc='2026-01-01T00:00:01Z'
    data_volume=@{device='1234'; available_bytes=($volumeFree + 4096)}
    docker_disk=@{device='1234'; inode='5678'; backend='orbstack'; allocated_bytes=($diskAllocation.allocated_bytes - 512)}
}
& {
    # Substitute only the second host observation. Exercise the real private receipt writer.
    function Get-MacDockerCleanupSample([string]$DockerExecutable) {
        if ($DockerExecutable -cne 'simulated-docker') { throw 'Unexpected Docker cleanup observer.' }
        return $cleanupAfter
    }
    $DockerCommand = 'simulated-docker'
    Write-CleanupSpace 'builder' $cleanupBefore $true
}
$spacePath = Join-Path $ownedRoot 'builder-cleanup-space.private.json'
$space = Get-Content -LiteralPath $spacePath -Raw | ConvertFrom-Json -AsHashtable
if (!$space.cleanup_succeeded -or $space.data_volume_status -cne 'measured' -or
    $space.docker_disk_status -cne 'measured' -or $space.data_available_delta_bytes -ne 4096 -or
    $space.docker_disk_allocated_delta_bytes -ne -512 -or (Test-Path -LiteralPath ($spacePath + '.pending'))) {
    throw 'Paired Mac cleanup samples did not record signed physical and available-byte deltas.'
}
$passed++; Write-Host 'PASS private paired Mac cleanup receipt'

$cleanupAfter.docker_disk.inode = '5679'
$cleanupAfter.data_volume = $null
$space = New-MacDockerCleanupSpaceReceipt 'scratch' $cleanupBefore $cleanupAfter $false
if ($space.cleanup_succeeded -or $space.data_volume_status -cne 'unavailable' -or
    $space.docker_disk_status -cne 'identity-changed' -or $null -ne $space.data_available_delta_bytes -or
    $null -ne $space.docker_disk_allocated_delta_bytes) {
    throw 'Unavailable or replaced Mac disk samples produced a misleading cleanup delta.'
}
$passed++; Write-Host 'PASS unavailable and replaced Mac cleanup sample rejection'

$packArguments = @{
    Tag=$Tag; ExpectedCommit=$packCommit; Platform='linux/amd64'; ServerArchive=$packNativeArchive
    ServerReport=$reportPath; ServerValidation=$runtimePath
}
$resumeCheckpointPath = $null
foreach ($case in @('success','build-failure','cleanup-failure','image-binary-mismatch','export-failure','resume','inputs-only')) {
    $packFake = @{
        case=$case; builder=$null; scratch=$null; imagePresent=($case -ceq 'resume'); unexpected=$null
        buildx=[Collections.Generic.List[string]]::new(); checkedBinaries=[Collections.Generic.List[string]]::new()
        checkpoint=$null
    }
    $packArguments.OutputDirectory = Join-Path $root ('package-' + $case)
    $packArguments.DockerCommand = 'Invoke-FakePackagingDocker'
    if ($case -ceq 'export-failure') { $packArguments.WithoutFfmpeg = $true }
    if ($case -ceq 'resume') {
        $packArguments.ImageCheckpoint = $resumeCheckpointPath
        $wrongArchive = Join-Path $root 'different-native-archive.json'
        $otherCheckpoint = Get-Content -LiteralPath $resumeCheckpointPath -Raw | ConvertFrom-Json -AsHashtable
        $otherCheckpoint.native_archive_sha256 = '0' * 64
        $otherCheckpoint | ConvertTo-Json | Set-Content -LiteralPath $wrongArchive
        $invalidResumes = @(
            @{options=@{ExistingImageId=$packImageId}; error='requires its verified -ImageCheckpoint'}
            @{options=@{ImageCheckpoint=$wrongArchive}; error='checkpoint mismatch for native_archive_sha256'}
            @{options=@{ImageCheckpoint=$resumeCheckpointPath; WithoutFfmpeg=$false}; error='FFmpeg option differs'}
            @{options=@{ImageCheckpoint=$resumeCheckpointPath; ExistingImageId=('sha256:' + 'f'*64)}; error='image ID differs'}
        )
        foreach ($invalid in $invalidResumes) {
            $attempt = $packArguments.Clone()
            $attempt.Remove('ImageCheckpoint')
            $attempt += $invalid.options
            $caught = $null
            try { $null = & $packager @attempt } catch { $caught = $_.Exception.Message }
            if (!$caught -or !$caught.Contains($invalid.error) -or $packFake.scratch -or
                $packFake.checkedBinaries.Count -or $packFake.buildx.Count) {
                throw "Invalid Docker resume was not rejected before export: $caught"
            }
            $passed++
        }
    }
    if ($case -ceq 'inputs-only') {
        $packArguments.ValidateInputsOnly = $true
        $packArguments.DockerCommand = $dockerStub
        $previousAttempts = @(Get-ChildItem -LiteralPath $packageScratchBase -Directory -Name)
    }
    $failure = $null
    $packResult = $null
    try { $packResult = & $packager @packArguments | ConvertFrom-Json -AsHashtable } catch { $failure = $_.Exception.Message }
    $null = $packArguments.Remove('ImageCheckpoint')
    $null = $packArguments.Remove('WithoutFfmpeg')
    $null = $packArguments.Remove('ValidateInputsOnly')
    $expectedSequence = if ($case -cin @('resume','inputs-only')) { '' } else { 'create,build,rm' }
    if ($packFake.unexpected -or ($packFake.buildx -join ',') -cne $expectedSequence -or
        [bool]$packFake.builder -ne ($case -ceq 'cleanup-failure') -or
        (Get-Content -LiteralPath $otherTar -Raw) -cne 'independent attempt') {
        throw "Unexpected release builder lifecycle or cross-attempt mutation: $case ($failure / $($packFake.unexpected))"
    }
    if ($case -ceq 'inputs-only') {
        $newAttempts = @(Get-ChildItem -LiteralPath $packageScratchBase -Directory -Name | Where-Object { $_ -cnotin $previousAttempts })
        if ($failure -or !$packResult.success -or (Test-Path -LiteralPath $sentinel) -or
            (Test-Path -LiteralPath $packArguments.OutputDirectory) -or
            @($newAttempts | Where-Object { Test-Path -LiteralPath (Join-Path $packageScratchBase "$_/context") }).Count) {
            throw "Inputs-only packaging retained scratch or accessed Docker: $failure"
        }
    } elseif ($case -cin @('success','resume')) {
        if ($failure -or !$packResult -or !$packResult.success) { throw "Simulated packaging did not succeed: $case ($failure)" }
        $receipt = Get-Content -LiteralPath $packResult.report -Raw | ConvertFrom-Json -AsHashtable
        if ($case -ceq 'resume' -and ($receipt.with_ffmpeg -or $packFake.checkpoint.with_ffmpeg)) {
            throw 'Resuming a verified image changed its FFmpeg setting.'
        }
        $published = $packResult.archive
        if ($failure -or !$packResult.success -or $receipt.image_id -cne $packImageId -or
            (Get-Hash $published) -cne $packResult.sha256 -or
            (Get-Content -LiteralPath ($published + '.sha256') -Raw).TrimEnd() -cne ($packResult.sha256 + '  ' + [IO.Path]::GetFileName($published)) -or
            @('context','image-original.tar','image.tar',[IO.Path]::GetFileName($published) |
                Where-Object { Test-Path -LiteralPath (Join-Path $packFake.scratch $_) }).Count -or
            !(Test-Path -LiteralPath (Join-Path $packFake.scratch 'save.log') -PathType Leaf)) {
            throw "Successful packaging did not preserve output/evidence or clear owned scratch: $case ($failure)"
        }
        if ($case -ceq 'success' -and
            (Get-Content -LiteralPath (Join-Path $packFake.scratch 'buildx.log') -Raw).TrimEnd() -cne 'simulated build') {
            throw 'Removal overwrote or lost the package build log.'
        }
        Assert-DockerSaveArchive $published $packImageId $expectedTag
    } else {
        if (!$failure -or (Get-ChildItem -LiteralPath $packArguments.OutputDirectory -File -ErrorAction SilentlyContinue) -or
            !(Test-Path -LiteralPath (Join-Path $packFake.scratch 'context') -PathType Container) -or
            !(Test-Path -LiteralPath (Join-Path $packFake.scratch 'buildx.log') -PathType Leaf)) {
            throw "Package failure was not signalled or lost diagnostic evidence: $case ($failure)"
        }
        if ($case -ceq 'build-failure' -and
            (Get-Content -LiteralPath (Join-Path $packFake.scratch 'buildx.log') -Raw).TrimEnd() -cne 'simulated build failure') {
            throw 'Failed build output was not kept in the private log.'
        }
        if ($case -ceq 'cleanup-failure' -and
            ((Get-Content -LiteralPath (Join-Path $packFake.scratch 'builder-cleanup.log') -Raw).TrimEnd() -cne 'simulated cleanup failure' -or
             (Get-Content -LiteralPath (Join-Path $packFake.scratch 'builder-name.txt') -Raw).TrimEnd() -cne $packFake.builder)) {
            throw 'Retained builder identity and cleanup evidence were not recorded.'
        }
        if ($case -ceq 'export-failure' -and
            (Get-Content -LiteralPath (Join-Path $packFake.scratch 'save.log') -Raw).TrimEnd() -cne 'simulated export failure') {
            throw 'Failed export output was not kept in the private log.'
        }
    }
    if ($case -ceq 'export-failure') {
        $resumeCheckpointPath = Join-Path $packFake.scratch 'image-checkpoint.private.json'
        $resumeCheckpoint = Get-Content -LiteralPath $resumeCheckpointPath -Raw | ConvertFrom-Json -AsHashtable
        if ($resumeCheckpoint.image_id -cne $packImageId -or $resumeCheckpoint.with_ffmpeg -or !$packFake.checkpoint) {
            throw 'Export failure did not leave the verified checkpoint available for resume.'
        }
    } elseif ($case -cin @('build-failure','cleanup-failure','image-binary-mismatch')) {
        if (Test-Path -LiteralPath (Join-Path $packFake.scratch 'image-checkpoint.private.json')) {
            throw 'Checkpoint was written before successful image verification.'
        }
    }
    $passed++; Write-Host "PASS simulated Docker packaging lifecycle: $case"
}

$archive = Join-Path $root 'AudioLibServer-v0.8.4-docker-linux-amd64.tar.gz'
Copy-Item -LiteralPath (Join-Path $root 'validate-server-docker.ps1-valid.tar.gz') -Destination $archive
$hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath ($archive + '.sha256') -Value ($hash + '  ' + [IO.Path]::GetFileName($archive)) -Encoding utf8NoBOM
$dockerProof = @{success=$true;tag=$Tag;version='0.8.4';commit=$commit;platform='linux/amd64';image_tag=$expectedTag;image_id=$imageId;archive_sha256=$hash;runtime_validation='not-run'}
$dockerProof.binary_sha256='b'*64; $dockerProof.migrator_sha256='d'*64
foreach($pair in @{layout_revision=2;automatic_upgrade_compatible=$false;manual_bootstrap_required=$true;minimum_updater_version='0.9.0';old_updater_policy='refused'}.GetEnumerator()){$dockerProof[$pair.Key]=$pair.Value}
$dockerReport=Join-Path $root 'docker-package-report.json'
$dockerProof | ConvertTo-Json | Set-Content -LiteralPath $dockerReport -Encoding utf8NoBOM
foreach ($case in @('extra-data','source-hash','recorded-path')) {
    $fixtureDirectory=Join-Path $root ('fixture-' + $case)
    $null=New-Item -ItemType Directory -Path (Join-Path $fixtureDirectory 'data'),(Join-Path $fixtureDirectory 'music') -Force
    Set-Content -LiteralPath (Join-Path $fixtureDirectory 'data/library.db') -Value 'synthetic offline input only' -Encoding utf8NoBOM
    $wav=Join-Path $fixtureDirectory 'music/synthetic.wav'
    $bytes=[byte[]]::new(4096); [Text.Encoding]::ASCII.GetBytes('RIFF').CopyTo($bytes,0); [IO.File]::WriteAllBytes($wav,$bytes)
    $fixture=@{schema_version=1;audio_id=1;recorded_path='/music/synthetic.wav';source_sha256=(Get-FileHash -LiteralPath $wav -Algorithm SHA256).Hash.ToLowerInvariant()}
    if ($case -ceq 'extra-data') { Set-Content -LiteralPath (Join-Path $fixtureDirectory 'settings.json') -Value '{}' }
    if ($case -ceq 'source-hash') { $fixture.source_sha256='0'*64 }
    if ($case -ceq 'recorded-path') { $fixture.recorded_path='/private/working-library.wav' }
    $fixture | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $fixtureDirectory 'fixture.json') -Encoding utf8NoBOM
    $caught=$null
    try { & (Join-Path $PSScriptRoot 'validate-server-docker.ps1') -Tag $Tag -ExpectedCommit $commit -Platform linux/amd64 -DockerArchive $archive -PackageReport $dockerReport -FixtureDirectory $fixtureDirectory -DockerCommand $dockerStub *> $null } catch { $caught=$_.Exception.Message }
    if (!$caught -or (Test-Path -LiteralPath $sentinel) -or $caught -notmatch 'Fixture must contain only|fixture size/hash mismatch|fixture manifest') { throw "Pre-Docker fixture rejection failed: $case ($caught)" }
    $passed++; Write-Host "PASS pre-Docker fixture: $case"
}

# Run the actual validation entry point with a valid offline fixture and simulated
# Docker failures. The fake engine accepts cleanup commands only for the exact
# resource and run label expected by the scenario.
$fixture.recorded_path = '/music/synthetic.wav'
$fixture | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $fixtureDirectory 'fixture.json') -Encoding utf8NoBOM
function Invoke-FakeValidationDocker {
    $global:LASTEXITCODE = 0
    $operation = "$($args[0]) $($args[1])"
    $reference = $args[-1]
    switch ($operation) {
        'info --format' { return 'linux|x86_64|test' }
        'image load' { return }
        'image inspect' {
            if ($args[3] -ceq '{{.Id}}') { return $imageId }
            return "$imageId|linux|amd64|10001:10001|$fullVersion|$commit|[""/opt/audiolibserver/audiolib-server""]|disabled"
        }
        'run --rm' {
            $fake.nonce = ($args[[array]::IndexOf($args,'--label')+1] -split '=')[1]
            if ($args[3] -ceq "audiolib-validation-$($fake.nonce)-binaries") {
                if ($fake.case -ceq 'failed-probe') { $global:LASTEXITCODE = 42; return 'simulated probe output' }
                return "$($dockerProof.binary_sha256)  /opt/audiolibserver/audiolib-server", "$($dockerProof.migrator_sha256)  /opt/audiolibserver/audiolib-migrate"
            }
            if ($args[3] -ceq "audiolib-validation-$($fake.nonce)-seed") { return }
        }
        'volume create' {
            $fake.volume = $reference
            if ($fake.case -ceq 'lost-volume-response') { $global:LASTEXITCODE = 1 }
            return $reference
        }
        'volume inspect' { if ($reference -ceq $fake.volume) { return $fake.nonce } }
        'container create' {
            $fake.container = 'c' * 64
            if ($fake.case -ceq 'lost-container-response') { $global:LASTEXITCODE = 1; return }
            return $fake.container
        }
        'container inspect' {
            if ($reference -ceq $fake.container) {
                if ($args[3] -clike '*|{{.State.Running}}') { return "$($fake.nonce)|$($fake.running)" }
                return $fake.nonce
            }
        }
        'container start' {
            if ($reference -ceq $fake.container) { $fake.running = 'true'; $global:LASTEXITCODE = 1; return }
        }
        'container logs' {
            if ($reference -ceq $fake.container) { return 'synthetic failed container log' }
        }
        'container stop' {
            if ($reference -ceq $fake.container) { $fake.stopAttempted = $true; $global:LASTEXITCODE = 1; return }
        }
        'container rm' {
            if ($reference -ceq $fake.container) {
                if ($args -ccontains '--force') { $fake.forced = $true }
                if ($fake.running -ceq 'true' -and (!$fake.forced -or $fake.case -ceq 'failed-removal')) { $global:LASTEXITCODE = 1; return }
                $fake.container = $null; return
            }
        }
        'volume rm' {
            if ($reference -ceq $fake.volume) {
                if ($fake.container) { $global:LASTEXITCODE = 1; return }
                $fake.volume = $null; return
            }
        }
        { $_ -in @('container ls','volume ls') } {
            if ($args -ccontains "label=io.audiolib.validation=$($fake.nonce)") { return $fake[$args[0]] }
        }
    }
    $fake.unexpected = $operation
    throw "Unexpected fake Docker operation: $operation"
}
foreach ($case in @('failed-probe','lost-volume-response','lost-container-response','failed-stop','failed-removal')) {
    $fake = @{ case=$case; nonce=$null; container=$null; volume=$null; running='false'; stopAttempted=$false; forced=$false; unexpected=$null }
    $failure = $null
    try {
        & (Join-Path $PSScriptRoot 'validate-server-docker.ps1') -Tag $Tag -ExpectedCommit $commit -Platform linux/amd64 `
            -DockerArchive $archive -PackageReport $dockerReport -FixtureDirectory $fixtureDirectory -DockerCommand Invoke-FakeValidationDocker *> $null
    } catch { $failure = $_.Exception.Message }
    if (!$fake.nonce -or $fake.unexpected) { throw "Fake Docker case did not run as expected: $case ($failure / $($fake.unexpected))" }
    $validationRoot = Join-Path $taskRoot ('.rust-validation/server-docker-validation/' + $fake.nonce)
    $result = Get-Content -LiteralPath (Join-Path $validationRoot 'validation-report.json') -Raw | ConvertFrom-Json -AsHashtable
    if (!$failure -or $result.success -or $result.runtime_validation -cne 'failed' -or (Test-Path -LiteralPath (Join-Path $validationRoot 'token.env'))) { throw "Invalid failure proof: $case" }
    if ($case -ceq 'failed-removal') {
        if (!$fake.container -or !$fake.volume -or $result.cleanup_errors.Count -ne 2) { throw 'A retained validation resource was not reported.' }
    } elseif ($fake.container -or $fake.volume -or $result.cleanup_errors.Count) { throw "Owned validation resources remained: $case" }
    if ($case -cin @('failed-stop','failed-removal') -and (!$fake.stopAttempted -or !$fake.forced)) { throw 'Cleanup omitted stop/removal fallback.' }
    if ($case -ceq 'failed-probe' -and (Get-Content -LiteralPath (Join-Path $validationRoot 'binaries.private.log')) -cne 'simulated probe output') { throw 'Failed probe output was not retained before auto-removal.' }
    $passed++; Write-Host "PASS simulated Docker cleanup: $case"
}
Write-Host "$passed Docker/native boundary and lifecycle cases passed; no Docker daemon invoked."
