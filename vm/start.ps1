param([string]$Qemu = 'qemu-system-x86_64.exe')

$ErrorActionPreference = 'Stop'
$Qemu = (Get-Command -CommandType Application -Name $Qemu).Source
Push-Location -LiteralPath $PSScriptRoot
try {
    $accel = @('-accel', 'tcg,thread=multi')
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
    Write-Host 'To shut down, leave fullscreen (Ctrl+Alt+F in SDL), type system_powerdown here and press Enter.'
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
