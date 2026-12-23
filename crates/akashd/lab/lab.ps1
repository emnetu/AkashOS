# From the current source to a running container at http://127.0.0.1:7803, on a Windows
# PC that cannot run Docker itself. README.md next to this says what is emulated.
#
#   lab.ps1         build AkashOS, start it and open its window
#   lab.ps1 stop    stop AkashOS
#   lab.ps1 off     shut the emulated computer down
param([ValidateSet('up', 'stop', 'off')][string]$Do = 'up')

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
    Write-Host 'Starting the emulated Linux computer.'
    # No KVM, Hyper-V or WHPX on this PC, so every instruction is translated (tcg).
    # Windows makes room for this memory on C:, which is nearly full, so it stays small.
    # The emulated computer swaps to its own disk instead.
    $qemu = Start-Process "$build\qemu\qemu-system-x86_64.exe" -PassThru -WindowStyle Hidden `
        -WorkingDirectory $lab -ArgumentList '-machine', 'q35',
            '-accel', 'tcg,thread=multi,tb-size=1024', '-cpu', 'max', '-smp', '16', '-m', '4G',
            '-kernel', 'vmlinuz', '-initrd', 'initrd', '-append',
            '"root=/dev/vda rootfstype=ext4 modules=ext4 console=ttyS0 quiet mitigations=off"',
            '-drive', 'file=lab.qcow2,if=virtio,format=qcow2,cache=writeback,discard=unmap',
            '-netdev', 'user,id=net,hostfwd=tcp:127.0.0.1:7822-:22',
            '-device', 'virtio-net-pci,netdev=net', '-device', 'virtio-rng-pci',
            '-display', 'none', '-serial', 'file:serial.log', '-monitor', 'none'
    Set-Content "$lab\qemu.pid" $qemu.Id
    $qemu.PriorityClass = 'BelowNormal'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep 1
        & $ssh @there 'docker version >/dev/null 2>&1' 2>&1 | Out-Null
        if ($qemu.HasExited -or $clock.Elapsed.TotalSeconds -gt 240) {
            throw "The emulated computer did not start. See $lab\serial.log"
        }
    } while ($LASTEXITCODE -ne 0)
    Write-Host "Docker answered after $([int]$clock.Elapsed.TotalSeconds) seconds."
}

# Reaches into the emulated computer, so Windows sees AkashOS on its own 127.0.0.1.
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
