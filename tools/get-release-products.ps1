# tools/get-release-products.ps1
# Read the latest published client and server independently from GitHub.
#Requires -Version 7.3
[CmdletBinding()]
param(
    [switch]$UpdateReadme,
    [string]$Candidate
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
$repo = 'Freedragonlancer/AudioLib-Explorer'
$releaseUrl = "https://github.com/$repo/releases/tag"
$projection = '.[] | select(.draft == false and .prerelease == false) | {tag: .tag_name, assets: [.assets[] | select(.state == "uploaded" and .size > 0) | .name]}'
$published = @(gh api --paginate "repos/$repo/releases?per_page=100" --jq $projection | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object tag -CMatch '\Av(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\z' |
    Sort-Object { [version]$_.tag.Substring(1) } -Descending)

function Find-LatestProduct([string]$Prefix, [string[]]$Suffixes) {
    foreach ($release in $published) {
        $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        $identities = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($asset in $release.assets) {
            if (!$identities.Add([string]$asset)) { throw "Duplicate release assets on $($release.tag)." }
            $null = $names.Add([string]$asset)
        }
        $missing = @($Suffixes | Where-Object {
            $name = "$Prefix-$($release.tag)-$_"
            !$names.Contains($name) -or !$names.Contains("$name.sha256")
        })
        if (!$missing.Count) { return $release.tag }
    }
    throw "No complete stable release was found for $Prefix."
}

$client = Find-LatestProduct AudioLibExplorer @('win-x64-portable.zip','macos-arm64.zip')
$server = Find-LatestProduct AudioLibServer @('win-x64.zip','macos-arm64.tar.gz','linux-x64.tar.gz','docker-linux-amd64.tar.gz','docker-linux-arm64.tar.gz')
if ($UpdateReadme) {
    $entries = [ordered]@{
        'README.md' = "**最新正式版**　[客户端 $client]($releaseUrl/$client) · [服务端 $server]($releaseUrl/$server)"
        'README.en.md' = "**Latest stable releases** [Client $client]($releaseUrl/$client) · [Server $server]($releaseUrl/$server)"
    }
    $block = [regex]::new('(?ms)^<!-- BEGIN RELEASE DOWNLOADS -->\r?\n.*?^<!-- END RELEASE DOWNLOADS -->')
    $updates = foreach ($name in $entries.Keys) {
        $path = Join-Path $root $name
        $contents = [IO.File]::ReadAllText($path)
        if ($block.Matches($contents).Count -ne 1) { throw "Expected one release download block in $name." }
        $newline = if ($contents.Contains([string][char]13 + [char]10)) { [string][char]13 + [char]10 } else { [string][char]10 }
        $replacement = @('<!-- BEGIN RELEASE DOWNLOADS -->', $entries[$name], '<!-- END RELEASE DOWNLOADS -->') -join $newline
        [pscustomobject]@{ path = $path; body = $block.Replace($contents, $replacement) }
    }
    foreach ($update in $updates) { [IO.File]::WriteAllText($update.path, $update.body) }
}
$result = [ordered]@{ client_tag = $client; server_tag = $server }
if ($Candidate) {
    $result.server_comparison = & (Join-Path $PSScriptRoot 'release-server-changes.ps1') -Root $root -ServerTag $server -Candidate $Candidate
}
[pscustomobject]$result
