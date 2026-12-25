# tools/release-server-changes.ps1
# Read-only comparison with the last published server tree.
#Requires -Version 7.3
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('\Av\d+\.\d+\.\d+\z')][string]$ServerTag,
    [string]$Candidate = 'HEAD',
    [string]$Root = (Split-Path -Parent $PSScriptRoot)
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

function Read-ReleaseGit([string[]]$Arguments) { git -C $Root @Arguments }

function Read-WorkspaceVersionInput([string]$Commit, [string]$Path) {
    $manifest = (Read-ReleaseGit @('show',"$($Commit):Cargo.toml")) -join [char]10
    $version = [regex]::Match($manifest, '(?m)^\[workspace\.package\]\n[^\[]*?^version = "(?<version>\d+\.\d+\.\d+)"$')
    if (!$version.Success) { throw 'Workspace version cannot be determined.' }
    if ($Path -eq 'Cargo.toml') {
        return $manifest.Remove($version.Groups['version'].Index, $version.Groups['version'].Length).Insert($version.Groups['version'].Index, '<workspace-version>')
    }
    $line = 'version = "' + $version.Groups['version'].Value + '"'
    $lock = (Read-ReleaseGit @('show',"$($Commit):Cargo.lock")) -join [char]10
    $blocks = $lock -csplit '(?m)(?=^\[\[package\]\]$)'
    return (($blocks | ForEach-Object {
        if ($_ -cmatch '(?m)^name = "audiolib-[^"]+"$' -and $_ -cnotmatch '(?m)^source = ') {
            $_ -creplace ('(?m)^' + [regex]::Escape($line) + '$'), 'version = "<workspace-version>"'
        } else { $_ }
    }) -join '')
}

$server = Read-ReleaseGit @('rev-parse','--verify',"refs/tags/$ServerTag^{commit}")
$head = Read-ReleaseGit @('rev-parse','--verify','--end-of-options',"$Candidate^{commit}")
$changes = @(Read-ReleaseGit @('-c','core.quotePath=false','diff','--name-only','--no-renames',$server,$head,'--'))
$serverInputs = @(foreach ($path in $changes) {
    # Unknown paths, shared crates, packaged documents and dependency changes
    # should keep the server in scope. Normalize the workspace version bump only.
    if ($path -cmatch '\A(?:app/audiolib-(?:cli|desktop)/|\.agents/skills/audiolib-explorer/)') { continue }
    if ($path -cin @('Cargo.toml','Cargo.lock') -and
        (Read-WorkspaceVersionInput $server $path) -ceq (Read-WorkspaceVersionInput $head $path)) { continue }
    if ($path -cin @('README.md','README.en.md','doc/INDEX.md','doc/Rust_Release_Notes.md','doc/Rust_Versioning.md','tools/release-scopes.json') -or
        $path -cmatch '\Adoc/Rust_Release_\d+\.\d+\.\d+\.md\z') { continue }
    $path
})
[pscustomobject]@{
    candidate = $head
    server_tag = $ServerTag
    server_commit = $server
    server_required = [bool]$serverInputs.Count
    changed_server_inputs = $serverInputs
}
