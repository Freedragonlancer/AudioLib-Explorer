# tools/test-release-container.ps1
# Simulate Docker's process exit, automatic removal, and cleanup races offline.
#Requires -Version 7.3
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$runner = Join-Path $PSScriptRoot 'run-release-container.ps1'
$root = Join-Path ([IO.Path]::GetTempPath()) ('audiolib-release-container-' + [guid]::NewGuid().ToString('N'))
$null = [IO.Directory]::CreateDirectory($root)
$fakeDocker = Join-Path $root 'docker.ps1'
$statePath = Join-Path $root 'state.json'
$id = 'a' * 64

try {
    @'
$statePath = Join-Path $PSScriptRoot 'state.json'
$s = Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json -AsHashtable
$dockerArgs = @($args)
$code = 0
switch ($dockerArgs[0]) {
    'run' {
        $s.run = $dockerArgs
        $s.label = $dockerArgs[[Array]::IndexOf($dockerArgs, '--label') + 1]
        $s.present = $s.scenario -notin @('auto', 'auto-failure')
        if ($s.scenario -in @('auto-failure', 'start-failure', 'stuck-failure')) { $code = 23 }
        'release output'
    }
    'container' {
        if ($dockerArgs[1] -eq 'ls') {
            if (($dockerArgs -join ' ') -cne "container ls --all --no-trunc --filter label=$($s.label) --format {{.ID}}") {
                throw 'Unexpected container inventory scope.'
            }
            $s.queries++
            if ($s.scenario -eq 'daemon-race' -and $s.queries -ge 3) { $s.present = $false }
            if ($s.present) { 'a' * 64 }
        } elseif ($dockerArgs[1] -eq 'rm') {
            $s.remove = $dockerArgs
            if ($s.scenario -eq 'daemon-race') { $code = 1 }
            if ($s.scenario -notin @('daemon-race', 'stuck-success', 'stuck-failure')) { $s.present = $false }
        } else { throw 'Unexpected Docker container operation.' }
    }
    default { throw 'Unexpected Docker operation.' }
}
ConvertTo-Json -InputObject $s -Depth 4 | Set-Content -LiteralPath $statePath
exit $code
'@ | Set-Content -LiteralPath $fakeDocker

    foreach ($scenario in 'auto', 'auto-failure', 'start-failure', 'daemon-race', 'stuck-success', 'stuck-failure') {
        @{ scenario=$scenario; queries=0; remove=@() } | ConvertTo-Json | Set-Content -LiteralPath $statePath
        $failure = $null
        $warnings = @()
        $arguments = @{
            DockerCommand=$fakeDocker; Platform='linux/amd64'; Image='builder:fixed'
            WorkDirectory='/work/source'; HostName='audiolib-release-linux-amd64'
            User='1000:1000'; Cpus=2.5; Environment=@('MODE=package')
            Mount=@('type=bind,src=/host workspace,dst=/work/source', 'type=volume,src=build-cache,dst=/cache')
            Command=@('/bin/bash', '-ec', 'printf "%s" "hello world"')
        }
        try { $output = & $runner @arguments -WarningVariable warnings -WarningAction SilentlyContinue }
        catch { $failure = $_.Exception.Message }
        $actualExit = $LASTEXITCODE
        $state = Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json -AsHashtable
        if ($state.label -cnotmatch '^io\.audiolib\.release\.run=[a-f0-9]{32}$') { throw 'Invalid per-run ownership label.' }
        $nonce = $state.label.Split('=')[1]
        $expectedRun = @('run', '--rm', '--init', '--sig-proxy=true', '--platform', 'linux/amd64', '--name',
            "audiolib-release-amd64-$nonce", '--label', $state.label, '--workdir', '/work/source', '--entrypoint', '/bin/bash',
            '--hostname', 'audiolib-release-linux-amd64', '--user', '1000:1000', '--cpus', '2.5',
            '--mount', $arguments.Mount[0], '--mount', $arguments.Mount[1], '--env', 'MODE=package', 'builder:fixed',
            '-ec', $arguments.Command[2])
        if (($state.run -join [char]0) -cne ($expectedRun -join [char]0)) { throw 'Docker job arguments changed or were split.' }
        $autoRemoved = $scenario -in @('auto', 'auto-failure')
        if ($autoRemoved) {
            if ($state.remove.Count -or $state.queries -ne 1) { throw "Already removed container was targeted ($scenario)." }
        } else {
            $expectedQueries = switch ($scenario) {
                'daemon-race' { 3 }
                'start-failure' { 2 }
                default { 5 }
            }
            if (($state.remove -join ' ') -cne "container rm --force --volumes $id" -or $state.queries -ne $expectedQueries) {
                throw "Expected exact owned container removal and verification ($scenario)."
            }
        }
        if ($scenario -eq 'stuck-success') {
            if ($failure -cnotmatch 'cleanup incomplete' -or !$state.present) { throw 'Cleanup failure was not reported.' }
        } else {
            $expectedExit = if ($scenario -in @('auto-failure', 'start-failure', 'stuck-failure')) { 23 } else { 0 }
            $stuck = $scenario -eq 'stuck-failure'
            if ($failure -or $actualExit -ne $expectedExit -or $output -cne 'release output' -or
                $state.present -ne $stuck -or ($warnings.Count -gt 0) -ne $stuck) {
                throw "Unexpected release job result ($scenario)."
            }
        }
        Write-Host "PASS Docker release container $scenario"
    }
} finally {
    [IO.File]::Delete($fakeDocker)
    [IO.File]::Delete($statePath)
    [IO.Directory]::Delete($root)
}
