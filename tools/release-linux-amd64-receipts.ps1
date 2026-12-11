# tools/release-linux-amd64-receipts.ps1
# Private native handoff and cache-maintenance evidence for the AMD64 lane.
function Read-AudioLibAmd64Receipt([string]$Path, [long]$Limit) {
    Assert-AudioLibUnlinkedPath $Path
    if (!(Test-Path -LiteralPath $Path)) { return $null }
    $file = Get-Item -LiteralPath $Path -Force
    if ($file.PSIsContainer -or $file.Length -le 0 -or $file.Length -gt $Limit) {
        throw "Invalid AMD64 receipt: $([IO.Path]::GetFileName($Path))."
    }
    $data = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json -AsHashtable
    if ($data -isnot [Collections.IDictionary]) { throw 'Invalid AMD64 receipt object.' }
    return $data
}

function Write-AudioLibAmd64Receipt([string]$Path, [Collections.IDictionary]$Receipt) {
    Assert-AudioLibUnlinkedPath $Path
    $temp = $Path + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
    $stream = [IO.File]::Open($temp,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject $Receipt -Depth 6))
        $stream.Write($bytes, 0, $bytes.Length)
    } finally { $stream.Dispose() }
    [IO.File]::Move($temp, $Path, $true)
}

function Save-AudioLibAmd64NativeHandoff([string]$Root, [string]$RunPath, [string]$Tag, [string]$Commit, [string]$Triple) {
    $archiveName = "AudioLibServer-$Tag-linux-x64.tar.gz"
    $archivePath = Join-Path $Root "dist/latest/$archiveName"
    $packageReportName = "AudioLibServer-$Tag-linux-x64-report.json"
    $packageReportPath = Join-Path $Root "dist/latest/$packageReportName"
    $validationPath = Join-Path $RunPath 'server-validation.json'
    $package = Read-AudioLibAmd64Receipt $packageReportPath 1048576
    $validation = Read-AudioLibAmd64Receipt $validationPath 1048576
    $version = $Tag.Split('-')[0].Substring(1)
    foreach ($proof in @($package,$validation)) {
        if (!$proof -or $proof.success -isnot [bool] -or !$proof.success -or $proof.tag -cne $Tag -or $proof.target -cne $Triple -or
            $proof.commit -cne $Commit -or $proof.version -cne $version -or $proof.archive_sha256 -cnotmatch '^[a-f0-9A-F]{64}$' -or
            $proof.binary_sha256 -cnotmatch '^[a-f0-9A-F]{64}$' -or $proof.migrator_sha256 -cnotmatch '^[a-f0-9A-F]{64}$') {
            throw 'The successful AMD64 pipeline did not produce a matching native package and acceptance receipt.'
        }
    }
    if ($validation.archive_sha256 -ine $package.archive_sha256 -or $validation.binary_sha256 -ine $package.binary_sha256 -or
        $validation.migrator_sha256 -ine $package.migrator_sha256) { throw 'The AMD64 native package and acceptance identities differ.' }
    $sidecar = $archivePath + '.sha256'
    $sourcePaths = @($archivePath, $sidecar, $packageReportPath, $validationPath)
    foreach ($path in $sourcePaths) { Assert-AudioLibUnlinkedPath $path }
    $hashes = @(foreach ($path in $sourcePaths) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() })
    $checksumLine = (Get-Content -LiteralPath $sidecar -Raw).TrimEnd()
    if ($hashes[0] -ine $validation.archive_sha256 -or $checksumLine -ine ($hashes[0] + '  ' + $archiveName)) {
        throw 'The AMD64 native archive or checksum differs from the accepted SHA256.'
    }

    $handoffDirectory = Join-Path $RunPath 'native-handoff'
    Assert-AudioLibUnlinkedPath $handoffDirectory
    $handoff = [ordered]@{
        schema_version=1; status='native-accepted'; tag=$Tag; commit=$Commit; target=$Triple
        archive=$archiveName; archive_sha256=$hashes[0]; checksum_sha256=$hashes[1]
        package_report=$packageReportName; package_report_sha256=$hashes[2]
        acceptance='server-validation.json'; acceptance_sha256=$hashes[3]
    }
    if (!(Test-Path -LiteralPath $handoffDirectory)) {
        $temp = Join-Path $RunPath ('native-handoff.' + [guid]::NewGuid().ToString('N') + '.tmp')
        $null = New-Item -ItemType Directory -Path $temp
        for ($index = 0; $index -lt $sourcePaths.Count; $index++) {
            $copy = Join-Path $temp ([IO.Path]::GetFileName($sourcePaths[$index]))
            [IO.File]::Copy($sourcePaths[$index], $copy)
            if ((Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash -ine $hashes[$index]) {
                throw 'The accepted AMD64 inputs changed during the private handoff.'
            }
        }
        Write-AudioLibAmd64Receipt (Join-Path $temp 'amd64-native-handoff.json') $handoff
        [IO.Directory]::Move($temp, $handoffDirectory)
        return $handoff
    }

    $existing = Read-AudioLibAmd64Receipt (Join-Path $handoffDirectory 'amd64-native-handoff.json') 16384
    # Revalidation can rewrite timestamps in its report. Archive identity stays
    # immutable, and the original accepted report must still match its own hash.
    if (!$existing -or $existing.schema_version -ne 1 -or $existing.status -cne 'native-accepted' -or
        $existing.tag -cne $Tag -or $existing.commit -cne $Commit -or $existing.target -cne $Triple -or
        $existing.archive -cne $archiveName -or $existing.archive_sha256 -cne $hashes[0] -or
        $existing.checksum_sha256 -cne $hashes[1] -or $existing.package_report -cne $packageReportName -or
        $existing.package_report_sha256 -cnotmatch '^[a-f0-9]{64}$' -or $existing.acceptance -cne 'server-validation.json' -or
        $existing.acceptance_sha256 -cnotmatch '^[a-f0-9]{64}$') {
        throw 'The immutable AMD64 native handoff belongs to different inputs.'
    }
    $copyNames = @($archiveName, ($archiveName + '.sha256'), $existing.package_report, $existing.acceptance)
    $copyHashes = @($existing.archive_sha256,$existing.checksum_sha256,$existing.package_report_sha256,$existing.acceptance_sha256)
    for ($index = 0; $index -lt $copyNames.Count; $index++) {
        $copy = Join-Path $handoffDirectory $copyNames[$index]
        Assert-AudioLibUnlinkedPath $copy
        if ((Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash -ine $copyHashes[$index]) {
            throw 'The immutable AMD64 native handoff files have changed.'
        }
    }
    return $existing
}

function Get-AudioLibAmd64CleanupProof([string]$StatePath, [string]$Target, [double]$Budget, [string]$Commit) {
    $state = Read-AudioLibAmd64Receipt $StatePath 4194304
    $stage = if ($state -and $state.stages) { $state.stages['build-cache-cleanup'] }
    if (!$stage -or $stage.status -cnotin @('passed','reused') -or $state.status -cne 'passed' -or
        $state.commit -cne $Commit -or $stage.source_commit -cne $Commit) {
        throw 'The AMD64 pipeline has no successful cleanup stage for the accepted commit.'
    }
    $attempt = Get-AudioLibCanonicalPath $stage.log_directory
    $attempts = Join-Path ([IO.Path]::GetDirectoryName($StatePath)) 'attempts'
    if ([IO.Path]::GetDirectoryName($attempt) -cne $attempts -or
        [IO.Path]::GetFileName($attempt) -cnotmatch '^build-cache-cleanup-[a-f0-9]{32}$') {
        throw 'The AMD64 cleanup log must be inside its release attempt directory.'
    }
    $report = Read-AudioLibAmd64Receipt (Join-Path $attempt 'stdout.log') 1048576
    if (!$report -or $report.schema_version -ne 1 -or $report.action -cne 'Run' -or $report.mode -cne 'Intermediate' -or
        $report.status -cne 'passed' -or $report.ownership -cne 'registered' -or $report.target -cne $Target -or $report.max_gib -ne $Budget -or
        $report.budget_met -isnot [bool] -or !$report.budget_met -or
        $report.remaining_bytes -isnot [long] -or $report.remaining_bytes -lt 0 -or $report.remaining_bytes -gt [long]($Budget * 1GB)) {
        throw 'AMD64 cache cleanup did not prove that the registered target is within its release budget.'
    }
    return @{stage_status=$stage.status;remaining_bytes=$report.remaining_bytes}
}
