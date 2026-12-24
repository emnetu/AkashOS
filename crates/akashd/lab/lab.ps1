# From the current source to a running container at http://127.0.0.1:7803, on a Windows
# PC without Docker. README.md next to this says what runs where.
#
#   lab.ps1         build AkashOS, start it and open its window
#   lab.ps1 on      only start the virtual computer that has Docker
#   lab.ps1 stop    stop AkashOS
#   lab.ps1 off     shut the virtual computer down
param([ValidateSet('up', 'on', 'stop', 'off')][string]$Do = 'up')

$build = 'D:\akash-build'
$lab = "$build\lab"
$port = 7803
$ssh = "$env:SystemRoot\System32\OpenSSH\ssh.exe"
$there = '-F', "$lab\ssh_config", 'akash-lab'

function Test-Running([string]$PidFile, [string]$Name) {
    if (-not (Test-Path $PidFile)) { return $false }
    $process = Get-Process -Id (Get-Content $PidFile) -ErrorAction SilentlyContinue
    return $null -ne $process -and $process.ProcessName -eq $Name
}

function Start-Computer {
    if (Test-Running "$lab\qemu.pid" 'qemu-system-x86_64') { return }
    Write-Host 'Starting the virtual Linux computer.'
    # Windows' own virtualization (whpx) runs the programs directly. Where it is off, every
    # instruction is translated instead (tcg), many times slower. With whpx, a timer that
    # uses the TSC deadline never goes off, so Linux gets the older kind.
    # Other work on this PC needs the rest of its memory. This computer swaps to its own
    # disk instead.
    $qemu = Start-Process "$build\qemu\qemu-system-x86_64.exe" -PassThru -WindowStyle Hidden `
        -WorkingDirectory $lab -ArgumentList '-machine', 'q35',
            '-accel', 'whpx', '-accel', 'tcg,thread=multi,tb-size=1024',
            '-cpu', 'max,-tsc-deadline', '-smp', '8', '-m', '6G',
            '-kernel', 'vmlinuz', '-initrd', 'initrd', '-append',
            '"root=/dev/vda rootfstype=ext4 modules=ext4 console=ttyS0 quiet mitigations=off"',
            '-drive', 'file=lab.qcow2,if=virtio,format=qcow2,cache=writeback,discard=unmap',
            '-netdev', 'user,id=net,hostfwd=tcp:127.0.0.1:7822-:22',
            '-device', 'virtio-net-pci,netdev=net', '-device', 'virtio-rng-pci',
            '-display', 'none', '-vga', 'none', '-serial', 'file:serial.log', '-monitor', 'none'
    Set-Content "$lab\qemu.pid" $qemu.Id
    # A virtual processor that has to wait for this PC's other work holds up all the others,
    # and then even starting Linux takes minutes.
    $qemu.PriorityClass = 'AboveNormal'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep 1
        & $ssh @there 'docker version >/dev/null 2>&1' 2>&1 | Out-Null
        if ($qemu.HasExited -or $clock.Elapsed.TotalSeconds -gt 240) {
            throw "The virtual computer did not start. See $lab\serial.log"
        }
    } while ($LASTEXITCODE -ne 0)
    Write-Host "Docker answered after $([int]$clock.Elapsed.TotalSeconds) seconds."
}

# Reaches into the virtual computer, so Windows sees AkashOS on its own 127.0.0.1.
function Start-Tunnel {
    if (Test-Running "$lab\tunnel.pid" 'ssh') { return }
    $tunnel = Start-Process $ssh -PassThru -WindowStyle Hidden -ArgumentList `
        '-N', '-o', 'ExitOnForwardFailure=yes', '-o', 'ServerAliveInterval=15',
        '-L', "127.0.0.1:${port}:127.0.0.1:${port}", '-F', "$lab\ssh_config", 'akash-lab'
    Set-Content "$lab\tunnel.pid" $tunnel.Id
}

if ($Do -eq 'off') {
    if (Test-Running "$lab\qemu.pid" 'qemu-system-x86_64') {
        & $ssh @there poweroff
        Wait-Process -Id (Get-Content "$lab\qemu.pid") -Timeout 90
    }
    return
}

Start-Computer
Start-Tunnel
if ($Do -eq 'on') { return }

# The docker client calls ssh by name and has no option for its settings file.
New-Item -ItemType Directory -Force "$lab\bin" | Out-Null
Set-Content -Encoding ascii "$lab\bin\ssh.cmd" "@`"$ssh`" -F `"$lab\ssh_config`" %*"
$env:PATH = "$lab\bin;$build\docker-cli;$env:PATH"
$env:DOCKER_CONFIG = "$build\docker-cli\config"
$env:DOCKER_HOST = 'ssh://akash-lab'
$env:AKASH_PORT = $port

# From here on it is exactly what everyone else runs.
$launcher = Join-Path $PSScriptRoot '..\..\..\akash.cmd'
if ($Do -eq 'stop') { & $launcher stop } else { & $launcher }
exit $LASTEXITCODE
