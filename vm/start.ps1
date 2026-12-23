param(
    [string]$Qemu = 'qemu-system-x86_64.exe',
    [switch]$Project,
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

$zone = $env:TZ
if (-not $zone) {
    if ($PSVersionTable.PSEdition -eq 'Desktop') {
        $zone = [Windows.Globalization.Calendar,Windows.Globalization,ContentType=WindowsRuntime]::new().GetTimeZone()
    } else {
        [void][TimeZoneInfo]::TryConvertWindowsIdToIanaId([TimeZoneInfo]::Local.Id, [ref]$zone)
    }
}
if ($zone -cnotmatch '\A[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)*\z') {
    throw 'Set TZ to an IANA time zone such as America/Los_Angeles before starting AkashOS.'
}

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
    $options += '-fw_cfg', "name=opt/akash/zone,string=$zone"
    if ($Project) {
        Write-Host 'Opening Notebook on the guest disk. No host folder is shared.'
        Write-Host 'Tools here can change every file in this folder and reach the internet and other programs on this computer, just like programs you run yourself.'
        $options += '-fw_cfg', 'name=opt/akash/project,string=1'
    }
    $disk = Join-Path $PSScriptRoot 'state.qcow2'
    if (-not (Test-Path -LiteralPath $disk)) {
        [IO.File]::Copy((Join-Path $PSScriptRoot 'empty.qcow2'), $disk, $false)
    }
    Assert-HostReady
    Write-Host 'When AkashOS is ready, type next here and press Enter to open #next in the same window.'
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
