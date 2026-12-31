# tools/package-agent-skill.ps1
# Both tagged delivery and private Beta previews use these exact Git and privacy rules.
#Requires -Version 7.3
[CmdletBinding(DefaultParameterSetName='Release')]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(ParameterSetName='Preview',Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$CandidateCommit,
    [Parameter(ParameterSetName='Preview',Mandatory)][Parameter(ParameterSetName='Release')]
    [string]$OutputDirectory = 'dist/latest',
    [Parameter(ParameterSetName='Release')][string]$HandoffDirectory
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
$name = "AudioLibExplorer-$Tag-cli-skill.zip"
$assets = & (Join-Path $PSScriptRoot 'verify-release-assets.ps1') -Tag $Tag -ListExpectedAssets
if ($assets -cnotcontains $name) { throw 'This release does not ship the standalone CLI Skill.' }
if ($PSCmdlet.ParameterSetName -eq 'Preview') {
    $commit = $CandidateCommit
    $name = 'skill-preview.zip'
} else {
    $commit = & git -C $root rev-parse --verify "refs/tags/$Tag^{commit}"
}
if ($commit -cne (& git -C $root rev-parse HEAD)) { throw 'Switch to the release commit first.' }

$skill = 'audiolib-explorer'
$tree = "$($commit):.agents/skills/$skill"
$files = @('SKILL.md', 'agents/openai.yaml', 'references/asset-export.md',
    'references/cli-api.md', 'references/desktop-control.md', 'references/semantic-search.md', 'references/keyword-prompt.md',
    'references/waveform.md', 'references/sound-design.md','references/dsp.md','references/envelopes.md',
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
# Pin individual regular files. This excludes local-cli.json, untracked data and links.
$entries = @(& git -C $root ls-tree -r $tree -- @files)
if ($entries.Count -ne $files.Count -or @($entries -cnotmatch '^100644 blob ').Count) {
    throw 'The CLI Skill must contain all required regular files.'
}
$directory = [IO.Path]::GetFullPath($OutputDirectory, $root)
$null = [IO.Directory]::CreateDirectory($directory)
$archive = Join-Path $directory $name
if ([IO.File]::Exists($archive) -or [IO.File]::Exists("$archive.sha256")) {
    throw 'Use an empty destination to avoid overwriting accepted release files.'
}
$temp = Join-Path $directory ([guid]::NewGuid().ToString('N') + '.zip')
try {
    $timestamp = & git -C $root show -s --format=%ct $commit
    & git -C $root archive --format=zip "--mtime=@$timestamp" "--prefix=$skill/" "--output=$temp" $tree -- @files
    $zip = [IO.Compression.ZipFile]::OpenRead($temp)
    try {
        $payload = @($zip.Entries | Where-Object Name)
        if ($payload.Count -ne $files.Count) { throw 'Unexpected CLI Skill archive layout.' }
        foreach ($file in $files) {
            $entry = $zip.GetEntry("$skill/$file")
            if (!$entry -or !$entry.Length) { throw "Missing or empty Skill file $file." }
            $reader = [IO.StreamReader]::new($entry.Open(), [Text.UTF8Encoding]::new($false,$true),$false)
            try { $text = $reader.ReadToEnd() } finally { $reader.Dispose() }
            if ($text -match '(?i)(?<![a-z0-9_])[a-z]:[\\/]|\\\\[^\s\\]+\\|/(?:Users|home|Volumes)/|"(?:(?:dsp|synth)_)?cli_path"\s*:') {
                throw "Found a machine-specific path or binding in $file."
            }
        }
    } finally { $zip.Dispose() }
    $digest = (Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::Move($temp, $archive)
    [IO.File]::WriteAllText("$archive.sha256", "$digest  $name" + [char]10)
    if ($HandoffDirectory) {
        & (Join-Path $PSScriptRoot 'release-handoff.ps1') -Tag $Tag -ExpectedCommit $commit -HandoffDirectory $HandoffDirectory -Archive $archive -AcceptedSha256 $digest
    }
    [ordered]@{tag=$Tag;commit=$commit;archive=$archive;sha256=$digest;files=$files.Count} | ConvertTo-Json -Compress
} finally {
    if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
}
