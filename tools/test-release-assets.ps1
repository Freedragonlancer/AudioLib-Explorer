# tools/test-release-assets.ps1
# Synthetic, offline regressions for exact platform assets and release digests.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$validator = Join-Path $PSScriptRoot 'verify-release-assets.ps1'
$tempParent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd([IO.Path]::DirectorySeparatorChar)
$testRoot = [IO.Path]::GetFullPath((Join-Path $tempParent ('AudioLibReleaseAssets-' + [guid]::NewGuid().ToString('N'))))
if (!$testRoot.StartsWith($tempParent + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Test root escaped its temporary parent.' }
New-Item -ItemType Directory -Path $testRoot | Out-Null
$script:caseNumber = 0
$script:assertionCount = 0

function Packages([string]$ReleaseTag, [bool]$MacClient, [bool]$LinuxDocker = $false, [bool]$WinServer = $false) {
    "AudioLibExplorer-$ReleaseTag-win-x64-portable.zip"
    if ($MacClient) { "AudioLibExplorer-$ReleaseTag-macos-arm64.zip" }
    "AudioLibServer-$ReleaseTag-macos-arm64.tar.gz"
    if ($LinuxDocker) {
        "AudioLibServer-$ReleaseTag-linux-x64.tar.gz"
        "AudioLibServer-$ReleaseTag-docker-linux-amd64.tar.gz"
        "AudioLibServer-$ReleaseTag-docker-linux-arm64.tar.gz"
    }
    if ($WinServer) { "AudioLibServer-$ReleaseTag-win-x64.zip" }
}
function AssetNames([string[]]$PackageNames) {
    foreach ($packageName in $PackageNames) { $packageName; "$packageName.sha256" }
}
function Manifest([string]$ReleaseTag, [string[]]$Names, [object]$Prerelease = $ReleaseTag.Contains('-'), [string]$Title = "AudioLib Explorer $ReleaseTag", [string]$ActualTag = $ReleaseTag) {
    $script:caseNumber++
    $path = Join-Path $testRoot ("release-$script:caseNumber.json")
    $metadata = [ordered]@{tagName=$ActualTag; name=$Title; isPrerelease=$Prerelease; assets=@($Names | ForEach-Object { [ordered]@{name=$_} })}
    [IO.File]::WriteAllText($path, ($metadata | ConvertTo-Json -Depth 6), [Text.UTF8Encoding]::new($false))
    $path
}
function Accepted([string]$ReleaseTag, [string]$Metadata, [string[]]$ExpectedPackages, [string]$Directory) {
    $listed = @(& $validator -Tag $ReleaseTag -ListExpectedAssets)
    $expectedNames = @(AssetNames $ExpectedPackages)
    if (($listed -join '|') -cne ($expectedNames -join '|')) { throw 'Offline asset contract returned the wrong archive/sidecar names.' }
    $script:assertionCount++
    $arguments = @{Tag=$ReleaseTag; ReleaseJsonPath=$Metadata}
    if ($Directory) { $arguments.AssetDirectory = $Directory }
    $actual = @(& $validator @arguments 6>$null)
    if ($actual.Count -ne $ExpectedPackages.Count -or ($actual -join '|') -cne ($ExpectedPackages -join '|')) { throw 'Verifier returned the wrong package set.' }
    $script:assertionCount++
}
function Rejected([string]$Case, [scriptblock]$Action, [string]$Message) {
    $rejected = $false
    try { & $Action 6>$null | Out-Null } catch {
        if ($_.Exception.Message -notmatch $Message) { throw "Wrong failure for ${Case}: $($_.Exception.Message)" }
        $rejected = $true
    }
    if (!$rejected) { throw "Invalid case was accepted: $Case" }
    $script:assertionCount++
}
function Payloads([string]$Directory, [string[]]$PackageNames) {
    New-Item -ItemType Directory -Force -Path $Directory | Out-Null
    foreach ($packageName in $PackageNames) {
        [IO.File]::WriteAllText((Join-Path $Directory $packageName), "synthetic $packageName", [Text.UTF8Encoding]::new($false))
        $hash = (Get-FileHash -LiteralPath (Join-Path $Directory $packageName) -Algorithm SHA256).Hash
        [IO.File]::WriteAllText((Join-Path $Directory "$packageName.sha256"), "$hash  $packageName`n", [Text.Encoding]::ASCII)
    }
}

try {
    foreach ($releaseTag in @('v0.7.8', 'v0.8.2', 'v0.8.2-beta.2')) {
        $packages = @(Packages $releaseTag $false)
        $metadata = Manifest $releaseTag @(AssetNames $packages)
        Accepted $releaseTag $metadata $packages
    }
    foreach ($releaseTag in @('v0.8.3', 'v0.8.3-beta.1', 'v0.8.3-rc.0')) {
        $packages = @(Packages $releaseTag $true)
        $metadata = Manifest $releaseTag @(AssetNames $packages)
        Accepted $releaseTag $metadata $packages
    }
    foreach ($releaseTag in @('v0.8.4', 'v0.8.4-beta.1', 'v0.8.4-rc.0')) {
        $packages = @(Packages $releaseTag $true $true)
        $metadata = Manifest $releaseTag @(AssetNames $packages)
        Accepted $releaseTag $metadata $packages
    }
    foreach ($releaseTag in @('v0.8.5', 'v0.8.5-beta.1', 'v0.8.5-rc.0', 'v0.9.0', 'v1.0.0', 'v1.1.11')) {
        $packages = @(Packages $releaseTag $true $true $true)
        if ($packages.Count -ne 7) { throw 'Expected seven packages from 0.8.5 to 1.1.x.' }
        $metadata = Manifest $releaseTag @(AssetNames $packages)
        Accepted $releaseTag $metadata $packages
    }
    foreach ($releaseTag in 'v1.2.0-beta.1','v1.2.0-rc.0','v1.2.0','v1.3.0','v1.3.99') {
        $base = @(Packages $releaseTag $true $true $true)
        $skill = "AudioLibExplorer-$releaseTag-cli-skill.zip"
        $packages = $base + $skill
        $names = @(AssetNames $packages)
        Accepted $releaseTag (Manifest $releaseTag $names) $packages
        foreach ($entry in $skill,"$skill.sha256") {
            $missing = Manifest $releaseTag @($names | Where-Object { $_ -cne $entry })
            Rejected "missing $entry" { & $validator -Tag $releaseTag -ReleaseJsonPath $missing } 'Missing release assets'
        }
    }
    foreach ($releaseTag in 'v1.4.0-beta.1','v1.4.0-rc.0','v1.4.0','v1.10.0','v2.0.0') {
        $clap = "AudioLibDSP-$releaseTag-win-x64-clap.zip"
        $packages = @(Packages $releaseTag $true $true $true) + "AudioLibExplorer-$releaseTag-cli-skill.zip" + $clap
        $names = @(AssetNames $packages)
        $fixture = Join-Path $testRoot $releaseTag
        Payloads $fixture $packages
        $manifest = Manifest $releaseTag $names
        Accepted $releaseTag $manifest $packages $fixture
        foreach ($entry in $clap,"$clap.sha256") {
            $missing = Manifest $releaseTag @($names | Where-Object { $_ -cne $entry })
            Rejected "missing $entry" { & $validator -Tag $releaseTag -ReleaseJsonPath $missing } 'Missing release assets'
        }
        [IO.File]::AppendAllText((Join-Path $fixture $clap), 'changed')
        Rejected "modified $clap" { & $validator -Tag $releaseTag -ReleaseJsonPath $manifest -AssetDirectory $fixture } 'Checksum mismatch'
    }
    $oldClap = Manifest 'v1.3.0' @(AssetNames (@(Packages 'v1.3.0' $true $true $true) + 'AudioLibExplorer-v1.3.0-cli-skill.zip' + 'AudioLibDSP-v1.3.0-win-x64-clap.zip'))
    Rejected '1.3.0 with CLAP' { & $validator -Tag 'v1.3.0' -ReleaseJsonPath $oldClap } 'Unexpected release assets'
    $oldSkill = Manifest 'v1.1.11' @(AssetNames (@(Packages 'v1.1.11' $true $true $true) + 'AudioLibExplorer-v1.1.11-cli-skill.zip'))
    Rejected '1.1.11 with CLI Skill' { & $validator -Tag 'v1.1.11' -ReleaseJsonPath $oldSkill } 'Unexpected release assets'
    $winExtra = Manifest 'v0.8.4' @(AssetNames @(Packages 'v0.8.4' $true $true $true))
    Rejected '0.8.4 with added Windows server package' { & $validator -Tag 'v0.8.4' -ReleaseJsonPath $winExtra } 'Unexpected release assets'
    $winMissing = Manifest 'v0.8.5' @(AssetNames @(Packages 'v0.8.5' $true $true))
    Rejected '0.8.5 missing Windows server package' { & $validator -Tag 'v0.8.5' -ReleaseJsonPath $winMissing } 'Missing release assets'

    $tag = 'v0.8.4'
    $packages = @(Packages $tag $true $true)
    $names = @(AssetNames $packages)
    $metadata = Manifest $tag $names
    $missingMac = Manifest $tag @(AssetNames @(Packages $tag $false))
    Rejected 'new release missing Mac client' { & $validator -Tag $tag -ReleaseJsonPath $missingMac } 'Missing release assets'
    $oldExtra = Manifest 'v0.8.2' @(AssetNames @(Packages 'v0.8.2' $true))
    Rejected 'historical release with extra package' { & $validator -Tag 'v0.8.2' -ReleaseJsonPath $oldExtra } 'Unexpected release assets'
    $oldMacExtra = Manifest 'v0.8.3' @(AssetNames @(Packages 'v0.8.3' $true $true))
    Rejected '0.8.3 with added Linux/Docker packages' { & $validator -Tag 'v0.8.3' -ReleaseJsonPath $oldMacExtra } 'Unexpected release assets'
    foreach ($newPackage in $packages[3..5]) {
        $missingNames = @($names | Where-Object { $_ -cne $newPackage -and $_ -cne ($newPackage + '.sha256') })
        $missingPackage = Manifest $tag $missingNames
        Rejected "missing $newPackage" { & $validator -Tag $tag -ReleaseJsonPath $missingPackage } 'Missing release assets'
    }
    $extra = Manifest $tag @($names + 'private-report.json')
    Rejected 'extra asset' { & $validator -Tag $tag -ReleaseJsonPath $extra } 'Unexpected release assets'
    $duplicate = Manifest $tag @($names + $names[0])
    Rejected 'duplicate asset' { & $validator -Tag $tag -ReleaseJsonPath $duplicate } 'Duplicate or case-colliding'
    $caseDuplicate = Manifest $tag @($names + $names[0].ToLowerInvariant())
    Rejected 'case-colliding asset' { & $validator -Tag $tag -ReleaseJsonPath $caseDuplicate } 'Duplicate or case-colliding'
    $wrongCaseNames = @($names)
    $wrongCaseNames[0] = $wrongCaseNames[0].ToLowerInvariant()
    $wrongCase = Manifest $tag $wrongCaseNames
    Rejected 'wrong-case asset' { & $validator -Tag $tag -ReleaseJsonPath $wrongCase } 'Missing release assets.*Unexpected release assets'
    $wrongTitle = Manifest $tag $names $false 'AudioLib Explorer 0.8.4'
    Rejected 'wrong title' { & $validator -Tag $tag -ReleaseJsonPath $wrongTitle } 'Release title'
    $wrongTag = Manifest $tag $names $false "AudioLib Explorer $tag" 'v0.8.2'
    Rejected 'wrong actual tag' { & $validator -Tag $tag -ReleaseJsonPath $wrongTag } 'Release tag'
    $wrongStable = Manifest $tag $names $true
    Rejected 'stable marked prerelease' { & $validator -Tag $tag -ReleaseJsonPath $wrongStable } 'prerelease flag'
    $betaTag = 'v0.8.4-beta.1'
    $wrongBeta = Manifest $betaTag @(AssetNames @(Packages $betaTag $true $true)) $false
    Rejected 'beta marked stable' { & $validator -Tag $betaTag -ReleaseJsonPath $wrongBeta } 'prerelease flag'
    $wrongType = Manifest $tag $names 'false'
    Rejected 'string prerelease flag' { & $validator -Tag $tag -ReleaseJsonPath $wrongType } 'prerelease flag'
    foreach ($badTag in @('0.8.3', 'v0.08.3', 'v0.8.3-beta.01', 'v0.8.3-preview.1', '../v0.8.3')) {
        Rejected "invalid tag $badTag" { & $validator -Tag $badTag -ReleaseJsonPath $metadata } 'Tag.*canonical'
    }
    $arrayMetadata = Join-Path $testRoot 'array-metadata.json'
    [IO.File]::WriteAllText($arrayMetadata, ('[' + [IO.File]::ReadAllText($metadata) + ']'), [Text.UTF8Encoding]::new($false))
    Rejected 'array-shaped metadata' { & $validator -Tag $tag -ReleaseJsonPath $arrayMetadata } 'one JSON object'

    $downloads = Join-Path $testRoot 'downloads'
    Payloads $downloads $packages
    Accepted $tag $metadata $packages $downloads
    $oldPackages = @(Packages 'v0.8.2' $false)
    $oldMetadata = Manifest 'v0.8.2' @(AssetNames $oldPackages)
    $oldDownloads = Join-Path $testRoot 'old-downloads'
    Payloads $oldDownloads $oldPackages
    Accepted 'v0.8.2' $oldMetadata $oldPackages $oldDownloads

    $chosenPackage = $packages[1]
    $chosenPath = Join-Path $downloads $chosenPackage
    $chosenChecksum = Join-Path $downloads "$chosenPackage.sha256"
    [IO.File]::AppendAllText($chosenPath, 'corrupted')
    Rejected 'corrupted archive' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Checksum mismatch'
    Payloads $downloads $packages
    $digest = (Get-FileHash -LiteralPath $chosenPath -Algorithm SHA256).Hash
    [IO.File]::WriteAllText($chosenChecksum, "$($digest.ToLowerInvariant()) *$chosenPackage`n", [Text.Encoding]::ASCII)
    Accepted $tag $metadata $packages $downloads
    [IO.File]::WriteAllText($chosenChecksum, "$digest  WRONG.zip`n", [Text.Encoding]::ASCII)
    Rejected 'wrong checksum filename' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Malformed checksum'
    [IO.File]::WriteAllText($chosenChecksum, "$digest  $chosenPackage`n$digest  $chosenPackage`n", [Text.Encoding]::ASCII)
    Rejected 'multiple checksums' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Malformed checksum'
    [IO.File]::WriteAllText($chosenChecksum, "bad  $chosenPackage`n", [Text.Encoding]::ASCII)
    Rejected 'invalid digest' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Malformed checksum'
    Payloads $downloads $packages
    Move-Item -LiteralPath $chosenPath -Destination ($chosenPath + '.held')
    Rejected 'missing downloaded archive' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Downloaded asset is missing'
    Move-Item -LiteralPath ($chosenPath + '.held') -Destination $chosenPath
    Move-Item -LiteralPath $chosenChecksum -Destination ($chosenChecksum + '.held')
    Rejected 'missing checksum sidecar' { & $validator -Tag $tag -ReleaseJsonPath $metadata -AssetDirectory $downloads } 'Downloaded asset is missing'
    Move-Item -LiteralPath ($chosenChecksum + '.held') -Destination $chosenChecksum

    # Exercise the actual ZIP boundary in an isolated repository, including an
    # accidentally tracked binding, a local edit, and an invalid tagged file.
    $repo = Join-Path $testRoot 'repo'
    $tools = Join-Path $repo 'tools'
    $skill = Join-Path $repo '.agents/skills/audiolib-explorer'
    $null = New-Item -ItemType Directory -Path $tools,"$skill/agents","$skill/references","$skill/audio-process" -Force
    Copy-Item -LiteralPath $validator,(Join-Path $PSScriptRoot 'package-agent-skill.ps1') -Destination $tools
    $pack = Join-Path $tools 'package-agent-skill.ps1'
    $fixtureFiles = @('SKILL.md','agents/openai.yaml','references/asset-export.md',
        'references/cli-api.md','references/desktop-control.md','references/semantic-search.md',
        'references/waveform.md','references/sound-design.md','references/dsp.md','references/envelopes.md',
        'audio-process/references/constructive-dsp.md', 'audio-process/references/corrective-dsp.md',
        'audio-process/references/creative-dsp.md', 'audio-process/references/effect-chain-recipes.md',
        'audio-process/references/mix-dsp.md', 'audio-process/scripts/prepare_premix.py',
        'audio-process/scripts/transfer_gesture.py', 'references/ai-audio-generation.md',
        'references/art-direction.md', 'references/critical-listening.md',
        'references/design-guides/ambience.md', 'references/design-guides/creature.md',
        'references/design-guides/destruction.md', 'references/design-guides/explosion.md',
        'references/design-guides/foley.md', 'references/design-guides/impact.md',
        'references/design-guides/loop.md', 'references/design-guides/magic-energy.md',
        'references/design-guides/magic-experiments.md', 'references/design-guides/mechanical.md',
        'references/design-guides/organic-gore.md', 'references/design-guides/tonal.md',
        'references/design-guides/ui.md', 'references/design-guides/whoosh.md',
        'references/event-classification.md', 'references/in-game-review.md',
        'references/layer-design.md', 'references/premix.md',
        'references/source-selection.md', 'references/temporal-spectral-spatial.md',
        'references/variation-design.md',
        'audio-process/SKILL.md')
    foreach ($file in $fixtureFiles) {
        $path = Join-Path $skill $file
        $null = [IO.Directory]::CreateDirectory((Split-Path -Parent $path))
        [IO.File]::WriteAllText($path, "public $file")
    }
    [IO.File]::WriteAllText("$skill/audio-process/local-cli.json", '{"dsp_cli_path":"private"}')
    [IO.File]::WriteAllText("$skill/local-cli.json", '{"cli_path":"private"}')
    $PSNativeCommandUseErrorActionPreference = $true
    & git -C $repo init -q
    & git -C $repo add -f .agents
    & git -C $repo -c user.name=Fixture -c user.email=test@example.invalid -c commit.gpgSign=false commit -qm 'Skill'
    & git -C $repo -c tag.gpgSign=false tag v1.2.0
    [IO.File]::WriteAllText("$skill/SKILL.md", 'private local edit')
    $built = & $pack -Tag v1.2.0 | ConvertFrom-Json
    $zip = [IO.Compression.ZipFile]::OpenRead($built.archive)
    try {
        $entries = @($zip.Entries | Where-Object Name)
        if ($entries.Count -ne $fixtureFiles.Count) { throw 'Unexpected private or missing ZIP entries.' }
        foreach ($file in $fixtureFiles) {
            $reader = [IO.StreamReader]::new($zip.GetEntry("audiolib-explorer/$file").Open())
            try { if ($reader.ReadToEnd() -cne "public $file") { throw 'Skill payload differs from its tag.' } }
            finally { $reader.Dispose() }
        }
    } finally { $zip.Dispose() }
    $script:assertionCount++
    $expected = (Get-FileHash $built.archive).Hash.ToLowerInvariant() + '  AudioLibExplorer-v1.2.0-cli-skill.zip'
    if ((Get-Content -LiteralPath "$($built.archive).sha256" -Raw).Trim() -cne $expected) { throw 'Wrong CLI Skill checksum.' }
    $script:assertionCount++
    [IO.File]::WriteAllText("$skill/SKILL.md", 'private path /home/example/library')
    & git -C $repo -c user.name=Fixture -c user.email=test@example.invalid -c commit.gpgSign=false commit -qam 'Machine path'
    & git -C $repo -c tag.gpgSign=false tag v1.2.1
    Rejected 'wrong tag checkout' { & $pack -Tag v1.2.0 } 'Switch to the release commit'
    Rejected 'private path inside tracked content' { & $pack -Tag v1.2.1 } 'machine-specific path'

    Write-Host "Release asset regression passed: $script:assertionCount checks; historical four/six and 0.8.4 twelve and 0.8.5 fourteen and 1.2–1.3 sixteen and 1.4+ eighteen assets, tag/title/prerelease identity and SHA256 boundaries."
} finally {
    $resolvedRoot = [IO.Path]::GetFullPath($testRoot)
    if (!$resolvedRoot.StartsWith($tempParent + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($resolvedRoot) -notmatch '^AudioLibReleaseAssets-[0-9a-f]{32}$') { throw 'Unsafe test cleanup target.' }
    if (Test-Path -LiteralPath $resolvedRoot) {
        if ((Get-Item -LiteralPath $resolvedRoot -Force).Attributes -band [IO.FileAttributes]::ReparsePoint -or
            @(Get-ChildItem -LiteralPath $resolvedRoot -Recurse -Force -Attributes ReparsePoint).Count) { throw 'Linked test cleanup target.' }
        Remove-Item -LiteralPath $resolvedRoot -Recurse -Force
    }
}
