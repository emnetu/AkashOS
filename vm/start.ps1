param(
    [string]$Qemu = 'qemu-system-x86_64.exe',
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
function Assert-HostReady {
    if ([IO.DriveInfo]::new('C:\').AvailableFreeSpace -lt 6GB) {
        throw 'AkashOS needs at least 6 GiB free on C: for Windows to grow its page file.'
    }
    if ([Diagnostics.Process]::GetProcessesByName('qemu-system-x86_64').Length -gt 0) {
        throw 'Wait for the other qemu-system-x86_64 process to exit before starting AkashOS.'
    }
}

Assert-HostReady
if ($CheckOnly) { return }

$Qemu = (Get-Command -CommandType Application -Name $Qemu).Source
Push-Location -LiteralPath $PSScriptRoot
try {
    $accel = @('-accel', 'tcg,thread=multi,tb-size=512')
    $available = & $Qemu -accel help
    if ($LASTEXITCODE) { throw 'Unable to query QEMU accelerators.' }
    if ($available -contains 'whpx' -and (Get-CimInstance Win32_ComputerSystem -Property HypervisorPresent).HypervisorPresent) {
        $accel = @('-accel', 'whpx') + $accel
    }
    $displays = & $Qemu -display help
    if ($displays -contains 'sdl') {
        $display = 'sdl,gl=off,window-close=off'
    } elseif ($displays -contains 'gtk') {
        $display = 'gtk,gl=off,show-menubar=off,window-close=off'
    } else {
        throw 'AkashOS needs a QEMU build with a graphical display.'
    }

    $options = Get-Content -LiteralPath .\qemu.args
    $disk = Join-Path $PSScriptRoot 'state.qcow2'
    if (-not (Test-Path -LiteralPath $disk)) {
        [IO.File]::Copy((Join-Path $PSScriptRoot 'empty.qcow2'), $disk, $false)
    }
    Assert-HostReady
    Write-Host 'To shut down AkashOS safely, switch back to this terminal and press Enter.'
    & $Qemu @accel @options -display $display
    if ($LASTEXITCODE) { throw "QEMU exited with status $LASTEXITCODE." }
    $log = Get-Content -LiteralPath .\boot.log -Raw
    if ($log -notmatch 'AkashOS: service ready' -or $log -match 'AkashOS: session ended') {
        throw 'AkashOS could not keep the session running. See boot.log.'
    }
    if ($log -notmatch 'AkashOS: state unmounted') {
        throw 'AkashOS did not shut down cleanly. See boot.log.'
    }
} finally {
    Pop-Location
}
