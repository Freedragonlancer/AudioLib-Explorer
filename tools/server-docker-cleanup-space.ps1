# tools/server-docker-cleanup-space.ps1
# Private, read-only macOS storage measurements. Deltas include concurrent host
# activity and any reclamation that has reached the host by the second sample.

function Get-MacDockerDiskImage([string]$Endpoint, [string]$HomeDirectory = $HOME) {
    if (!$Endpoint.StartsWith('unix:///',[StringComparison]::Ordinal)) { return }
    $socket = $Endpoint.Substring('unix://'.Length)
    $link = [IO.FileInfo]::new($socket).ResolveLinkTarget($true)
    if ($link) { $socket = $link.FullName }
    switch -CaseSensitive ($socket) {
        (Join-Path $HomeDirectory '.orbstack/run/docker.sock') {
            $backend = 'orbstack'
            $path = Join-Path $HomeDirectory 'Library/Group Containers/HUAQ24HBR6.dev.orbstack/data/data.img.raw'
            $config = Join-Path $HomeDirectory '.orbstack/vmconfig.json'
            if ([IO.File]::Exists($config)) {
                $dataDirectory = ([IO.File]::ReadAllText($config) | ConvertFrom-Json -AsHashtable)['data_dir']
                if ($dataDirectory) {
                    if ($dataDirectory -isnot [string] -or ![IO.Path]::IsPathFullyQualified($dataDirectory)) { return }
                    $path = Join-Path $dataDirectory 'data.img.raw'
                }
            }
        }
        (Join-Path $HomeDirectory '.docker/run/docker.sock') {
            $backend = 'docker-desktop'
            $path = Join-Path $HomeDirectory 'Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw'
            $settings = Join-Path $HomeDirectory 'Library/Group Containers/group.com.docker'
            foreach ($name in 'settings-store.json','settings.json') {
                $config = Join-Path $settings $name
                if (![IO.File]::Exists($config)) { continue }
                $diskPath = ([IO.File]::ReadAllText($config) | ConvertFrom-Json -AsHashtable)['diskPath']
                if ($diskPath) {
                    if ($diskPath -isnot [string] -or ![IO.Path]::IsPathFullyQualified($diskPath)) { return }
                    $path = $diskPath
                }
                break
            }
        }
        default { return }
    }
    if ([IO.File]::Exists($path)) { return @{backend=$backend; path=$path} }
}

function ConvertFrom-MacDockerDiskStat([string]$Line) {
    if ($Line -cnotmatch '^(?<device>\d+) (?<inode>\d+) (?<blocks>\d+)$') { return }
    return @{
        device=$Matches.device; inode=$Matches.inode
        allocated_bytes=[long]([decimal]$Matches.blocks * 512)
    }
}

function ConvertFrom-MacDataVolumeDf([string]$Line) {
    if ($Line -cnotmatch '^\S+\s+\d+\s+\d+\s+(?<available>\d+)\s+\d+%\s+/System/Volumes/Data$') { return }
    return [long]([decimal]$Matches.available * 1024)
}

function Get-MacDockerCleanupSample([string]$DockerExecutable) {
    if (!$IsMacOS) { return }
    $previousExitCode = Get-Variable -Name LASTEXITCODE -Scope Global -ValueOnly -ErrorAction SilentlyContinue
    $sample = [ordered]@{
        sampled_at_utc=[DateTime]::UtcNow.ToString('o')
        data_volume=$null; docker_disk=$null
    }
    try {
        $df = @(& /bin/df -kP /System/Volumes/Data 2>$null)
        $dfSucceeded = $LASTEXITCODE -eq 0
        $device = @(& /usr/bin/stat -f '%d' /System/Volumes/Data 2>$null)
        if ($dfSucceeded -and $df.Count -eq 2 -and $LASTEXITCODE -eq 0 -and
            $device.Count -eq 1 -and $device[0] -cmatch '^\d+$') {
            $available = ConvertFrom-MacDataVolumeDf $df[1]
            if ($null -ne $available) { $sample.data_volume = @{device=$device[0]; available_bytes=$available} }
        }
    } catch {
        # Invalid or inaccessible samples remain null in the private receipt.
    }
    try {
        if ($env:DOCKER_HOST -and !$env:DOCKER_CONTEXT) {
            $endpoint = $env:DOCKER_HOST
        } else {
            $endpoint = (& $DockerExecutable context inspect --format '{{.Endpoints.docker.Host}}' 2>$null | Out-String).Trim()
            if ($LASTEXITCODE -ne 0) { $endpoint = '' }
        }
        $disk = Get-MacDockerDiskImage $endpoint
        if ($disk) {
            $stat = @(& /usr/bin/stat -L -f '%d %i %b' $disk.path 2>$null)
            if ($LASTEXITCODE -eq 0 -and $stat.Count -eq 1) {
                $sample.docker_disk = ConvertFrom-MacDockerDiskStat $stat[0]
                if ($sample.docker_disk) { $sample.docker_disk.backend = $disk.backend }
            }
        }
    } catch {
        # Sample the Data volume independently of the Docker backend.
    } finally {
        if ($null -ne $previousExitCode) { $global:LASTEXITCODE = $previousExitCode }
    }
    return $sample
}

function New-MacDockerCleanupSpaceReceipt([string]$Step, $Before, $After, [bool]$Succeeded) {
    $dataStatus = $diskStatus = 'unavailable'
    $dataDelta = $diskDelta = $null
    if ($Before.data_volume -and $After.data_volume) {
        $dataStatus = 'identity-changed'
        if ($Before.data_volume.device -ceq $After.data_volume.device) {
            $dataStatus = 'measured'
            $dataDelta = $After.data_volume.available_bytes - $Before.data_volume.available_bytes
        }
    }
    if ($Before.docker_disk -and $After.docker_disk) {
        $diskStatus = 'identity-changed'
        if ($Before.docker_disk.device -ceq $After.docker_disk.device -and
            $Before.docker_disk.inode -ceq $After.docker_disk.inode -and
            $Before.docker_disk.backend -ceq $After.docker_disk.backend) {
            $diskStatus = 'measured'
            $diskDelta = $After.docker_disk.allocated_bytes - $Before.docker_disk.allocated_bytes
        }
    }
    return [ordered]@{
        schema_version=1; cleanup=$Step; cleanup_succeeded=$Succeeded
        before=$Before; after=$After
        data_volume_status=$dataStatus; data_available_delta_bytes=$dataDelta
        docker_disk_status=$diskStatus; docker_disk_allocated_delta_bytes=$diskDelta
    }
}
