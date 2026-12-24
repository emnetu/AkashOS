# Builds AkashOS from the source next to this file, starts it and opens its window.
# Run it through akash.cmd. The Mac and Linux twin is akash: keep their words and steps
# the same. Plain ASCII, because Windows PowerShell 5.1 misreads anything else.

$PSNativeCommandUseErrorActionPreference = $false

# Whether akash.cmd <folder> lets AkashOS work in a folder. Off until changes there can be
# undone. The lab tries it with AKASH_FOLDERS=1.
$folders = $env:AKASH_FOLDERS

$usage = @"
akash.cmd         build AkashOS, start it and open its window
akash.cmd stop    stop it, keeping everything you pinned
$(if ($folders) { "akash.cmd FOLDER  the same, and let AkashOS work in that folder until you stop it`n" })
Set AKASH_PORT to use another port, and AKASH_NO_WINDOW to start without a window.
$(if ($folders) { @(
    "Programs in the folder share Docker's memory and every processor but one. Set AKASH_MEMORY"
    'to give them so many gigabytes instead, and AKASH_CPUS for so many processors.'
) -join "`n" })
"@

function Stop-Because([string]$Words) {
    Write-Host "`n$Words`n"
    exit 1
}

# What docker printed, as plain text. $LASTEXITCODE says whether it worked.
function Invoke-Docker {
    (& docker @args 2>&1 | ForEach-Object {
        # As text, an empty line on the error stream would be the name of its type.
        if ($_ -is [Management.Automation.ErrorRecord]) { $_.Exception.Message } else { $_ }
    }) -join "`n"
}

function Confirm-Docker {
    if (-not (Get-Command docker -CommandType Application -ErrorAction SilentlyContinue)) {
        # A window that was open during the installation hasn't heard of docker yet.
        $installed = "$env:ProgramFiles\Docker\Docker\resources\bin"
        if (Test-Path "$installed\docker.exe") {
            $env:PATH = "$installed;$env:PATH"
        } else {
            Stop-Because @'
AkashOS needs Docker, a free program that keeps it apart from the rest of your
computer. Docker isn't installed yet.

  1. Get it from https://www.docker.com/products/docker-desktop/
  2. Install it and start it.
  3. Run this again.
'@
        }
    }

    $system = Invoke-Docker version --format '{{.Server.Os}}'
    if ($LASTEXITCODE -ne 0) {
        Stop-Because @'
Docker is installed, but it isn't running.
Open Docker Desktop and wait until it says it is running.
Then run this again.
'@
    }
    if ($system -eq 'windows') {
        Stop-Because @'
Docker is set up for Windows containers, and AkashOS needs Linux ones.
Right-click the Docker icon near the clock and choose "Switch to Linux containers".
Then run this again.
'@
    }

    $null = Invoke-Docker buildx version
    if ($LASTEXITCODE -ne 0) {
        Stop-Because @'
Docker is missing the part that builds programs, called buildx.
Updating Docker Desktop adds it: https://www.docker.com/products/docker-desktop/
Then run this again.
'@
    }
}

# What a running AkashOS was given: the folder it works in, or that folder's repository.
# Asked for as numbers, because this window would garble a letter like an umlaut.
function Get-Given([string]$What) {
    $hex = Invoke-Docker container inspect --format `
        ('{{if .State.Running}}{{printf `%x` (index .Config.Labels `akashos.' + $What + '`)}}{{end}}') akashos
    if ($LASTEXITCODE -ne 0) { return '' }
    $hex = ($hex -split "`n")[-1]   # A warning can come before it.
    $bytes = @($hex -split '(..)' -ne '' | ForEach-Object { [Convert]::ToByte($_, 16) })
    [Text.Encoding]::UTF8.GetString([byte[]]$bytes)
}

# The real place of a folder. A link to it is only another name for it.
function Get-RealPath([string]$Path) {
    $inside = ''
    for ($at = Get-Item -LiteralPath $Path -Force; $at; $at = $at.Parent) {
        if ($at.LinkType) {
            $target = [IO.Path]::Combine($at.Parent.FullName, @($at.Target)[0])
            # Anything else, such as a disk that appears as a folder, is a real place.
            if ($target -like '[a-z]:*' -and [IO.Directory]::Exists($target)) {
                return Get-RealPath "$([IO.Path]::GetFullPath($target).TrimEnd('\'))$inside\"
            }
        }
        $inside = "\$($at.Name)$inside"
    }
    $Path
}

function Confirm-Folder {
    if ("$HOME\".StartsWith("$folder\", 'OrdinalIgnoreCase') -or -not (Split-Path $folder)) {
        Stop-Because 'That folder holds more than one project. Choose the folder of a single project.'
    }
}

# Whether the Linux that Docker runs on is new enough for a folder, and the most that programs
# in it may use together. AkashOS keeps the 2 GB it may need.
function Find-Limits {
    foreach ($wish in $env:AKASH_MEMORY, $env:AKASH_CPUS) {
        if ($wish -and $wish -notmatch '^[1-9]\d{0,5}$') {
            Stop-Because 'AKASH_MEMORY is a number of gigabytes and AKASH_CPUS a number of processors, like 6 and 2.'
        }
    }
    # Docker Desktop only has a part of this computer's memory. All of that counts.
    [long]$has, [int]$all, $groups, $linux = (Invoke-Docker info --format `
        '{{.MemTotal}} {{.NCPU}} {{.CgroupVersion}} {{.KernelVersion}}') -split ' '
    if ($groups -eq 1 -or $linux -match '^([0-4]\.|5\.[0-5](\D|$))') {
        Stop-Because @"
To work in a folder, AkashOS needs Linux 5.6 or newer with cgroup v2, and Docker here
runs on Linux $linux with cgroup v$groups.
Run wsl --update and restart Docker Desktop. Then run this again.
"@
    }
    $has = [math]::Floor($has / 1MB)
    $most = if ($env:AKASH_MEMORY) { [int]$env:AKASH_MEMORY * 1024 } else { $has }
    $script:memory = [math]::Max(1024, [math]::Min($most, $has - 2048))
    $script:cpus = if ($env:AKASH_CPUS) { [int]$env:AKASH_CPUS } else { $all - 1 }
    if ($cpus -lt 1 -or $cpus -gt $all) { $script:cpus = $all }
}

# What belongs to a folder is kept under this, because two folders can have the same name.
# Windows doesn't mind upper and lower case, so this doesn't either.
function Get-Id {
    $bytes = [Text.Encoding]::UTF8.GetBytes($folder.ToLowerInvariant())
    -join ([Security.Cryptography.SHA256]::Create().ComputeHash($bytes) | ForEach-Object { $_.ToString('x2') })
}

# The path in a small file of Git's, as seen from the folder $From. Never one on another
# computer, because even looking there would tell it who is asking.
function Get-Path([string]$From, [string]$File, [string]$Before = '^') {
    $note = [IO.FileInfo]$File
    if (-not $note.Exists -or $note.LinkType -eq 'SymbolicLink' -or $note.Length -gt 1MB) { return }
    if ([IO.File]::ReadAllText($File) -match "(?m)$Before(.+?)\s*$") {
        $path = [IO.Path]::Combine($From, $Matches[1])
        if ($path -like '[a-z]:*') { [IO.Path]::GetFullPath($path).TrimEnd('\') }
    }
}

# A second working copy of a repository, and a submodule, keep their history in another
# folder. A note in this one says where, but tools here could change that note. So it only
# counts if the other folder names this one too.
function Find-Repository {
    try {
        $at = Get-Path $folder "$folder\.git" '^gitdir: '
        # Tools here could have prepared anything inside the folder, so nothing there is read.
        if (-not $at -or "$at\".StartsWith("$folder\", 'OrdinalIgnoreCase')) { return '' }
        $common = Get-Path $at "$at\commondir"
        if ($common) { $at = $common }
        $back = @(Get-Path $at "$at\config" '^\s*worktree = ')
        foreach ($copy in Get-ChildItem -LiteralPath "$at\worktrees" -Directory -ErrorAction Ignore) {
            $note = Get-Path $copy.FullName "$($copy.FullName)\gitdir"
            if ($note) { $back += Split-Path $note }
        }
        if ($back -contains $folder) { return $at }
    } catch { }   # Whatever this can't read isn't a repository of this folder.
    ''
}

function Confirm-Wish {
    $history = if ($repository) {
        "`nIt can also read the Git history of this folder, which is kept in:`n$repository`n"
    }
    Write-Host @"

You are letting AkashOS work in this folder until you stop it:
$folder
$history
Tools here can change every file in this folder and reach the internet and other
programs on this computer, just like programs you run yourself.

"@
    if (-not (Test-Yes 'Type yes to go on')) { Stop-Because 'Nothing was changed.' }
}

function Test-Yes([string]$Question) { (Read-Host $Question) -match '^(y|yes)$' }

function Get-Image([string]$Name = 'akashos') {
    $id = Invoke-Docker image inspect --format '{{.Id}}' $Name
    if ($LASTEXITCODE -eq 0) { $id }
}

function Build-Tools {
    Write-Host 'Building the tools for your folder. The first time takes several minutes.'
    & docker build --provenance=false --tag akashos-tools `
        --file "$PSScriptRoot\crates\akash-live\Dockerfile" --target worker $PSScriptRoot
    if ($LASTEXITCODE -eq 0) { return }
    Stop-Because @"
The tools for your folder couldn't be built. The lines above say why.
If your internet connection dropped, run this again. It carries on where it stopped.
"@
}

function Build-Image {
    Write-Host 'Building AkashOS from source. The first time downloads up to 1 GB and takes several minutes.'
    & docker build --provenance=false --tag akashos $PSScriptRoot
    if ($LASTEXITCODE -eq 0) { return }
    if (-not $before) {
        Stop-Because @'
AkashOS couldn't be built. The lines above say why.
If your internet connection dropped, run this again. It carries on where it stopped.
'@
    }
    Write-Host "`nThis version couldn't be built, so here is the last one that worked."
}

# The port, if this very version is already running where it was asked to be.
function Get-RunningPort {
    $state = Invoke-Docker container inspect `
        --format '{{.State.Running}} {{.HostConfig.NetworkMode}} {{.Image}}' akashos
    if ($state -ne "true akashos $(Get-Image)") { return }
    if ((Get-Given folder) -ne $folder -or (Get-Given repository) -ne $repository) { return }
    if ($folder) {
        $state = Invoke-Docker container inspect --format '{{.State.Running}} {{.Image}}' akashos-tools
        if ($state -ne "true $(Get-Image akashos-tools)") { return }
    }
    $at = (Invoke-Docker port akashos 7777/tcp) -replace '.*:'
    if ($at -and (-not $env:AKASH_PORT -or $env:AKASH_PORT -eq $at)) { $at }
}

# Whether no new terminal opens and the person wants AkashOS to start again for one.
function Confirm-NewStart {
    if (-not $folder) { return $false }
    $null = Invoke-Docker exec akashos /akashd terminal-check
    if ($LASTEXITCODE -eq 0) { return $false }
    Write-Host @"

No new terminal opens in this folder:
$folder

Starting AkashOS again brings the terminal back. It ends every program that still runs
in there. Your files stay as they are, and so does everything you pinned.

"@
    Test-Yes 'Type yes to start it again'
}

# Ends every program in the tools' container from outside. A container next to it shares only
# its list of programs, and there root may end them all, however busy they keep the processor.
function Stop-Tools {
    $null = Invoke-Docker run --rm --pull never --network none --read-only `
        --pid container:akashos-tools --user 0:0 --entrypoint bash `
        --cap-drop ALL --cap-add KILL --security-opt no-new-privileges `
        akashos-tools -c 'kill -9 -1'
}

function Remove-Containers {
    # Asks nicely first, so the last change is safely on disk.
    $null = Invoke-Docker stop akashos
    $null = Invoke-Docker rm --force akashos akashos-tools
    foreach ($container in 'akashos', 'akashos-tools') {
        $null = Invoke-Docker container inspect $container
        if ($LASTEXITCODE -ne 0) { continue }
        if ($container -ne 'akashos') { Stop-Tools }
        $problem = Invoke-Docker rm --force $container
        if ($LASTEXITCODE -ne 0) {
            Stop-Because @"
Docker couldn't stop AkashOS. It said:
$problem
Wait a minute and try again. If that doesn't help, restart the computer.
"@
        }
    }
    foreach ($bridge in (Invoke-Docker volume ls --quiet --filter name=akashos-bridge-) -split "`n") {
        if ($bridge) { $null = Invoke-Docker volume rm $bridge }
    }
}

function Stop-Unstarted([string]$Problem) {
    Stop-Because "Docker couldn't start AkashOS. It said:`n$Problem"
}

# A network of its own, apart from every other container.
function Confirm-Network([string]$Name) {
    $null = Invoke-Docker network inspect $Name
    if ($LASTEXITCODE -eq 0) { return }
    $problem = Invoke-Docker network create $Name
    if ($LASTEXITCODE -ne 0) { Stop-Unstarted $problem }
}

# The folder's tools get a container and a network of their own, and a home that stays.
# They meet AkashOS only in the folder and at a socket. Installers start programs in /tmp and
# builds unpack there, so it may hold half as much as all of them may use.
function Start-Tools {
    Confirm-Network akashos-tools
    $problem = Invoke-Docker volume create --label "akashos.folder=$folder" "akashos-home-$id"
    if ($LASTEXITCODE -ne 0) { Stop-Unstarted $problem }
    $problem = Invoke-Docker run --detach --name akashos-tools --pull never `
        --network akashos-tools --volume "${folder}:/work" --volume "akashos-home-${id}:/home/workspace" `
        --volume "akashos-bridge-${id}:/bridge" `
        --tmpfs "/tmp:rw,exec,nosuid,nodev,mode=1777,size=$([math]::Floor($memory / 2))m" `
        --read-only --cap-drop ALL --security-opt no-new-privileges `
        --memory "${memory}m" --memory-swap "${memory}m" --pids-limit 2048 --cpus $cpus akashos-tools
    if ($LASTEXITCODE -ne 0) { Stop-Unstarted $problem }
    Wait-UntilReady akashos-tools "AkashOS can't work in that folder. To start it without, run akash.cmd." {
        Invoke-Docker exec akashos-tools test -S /bridge/pty.sock
    }
}

# Gives the running tools other limits, if somebody asked for that. Nothing in there ends.
function Set-Limits {
    if (-not $folder -or -not "$env:AKASH_MEMORY$env:AKASH_CPUS") { return }
    $problem = Invoke-Docker update --memory "${memory}m" --memory-swap "${memory}m" --cpus $cpus akashos-tools
    if ($LASTEXITCODE -ne 0) {
        Stop-Because @"
AkashOS is running, but Docker couldn't change what programs in the folder may use. It said:
$problem
"@
    }
}

function Start-Container {
    Remove-Containers
    Confirm-Network akashos
    $more = @()
    if ($folder) {
        Start-Tools
        $name = Split-Path $folder -Leaf
        $project = @{ path = "/projects/$name"; id = $id; bridge = '/bridge' }
        # Where it lies tells it apart from another folder of the same name.
        $inside = [IO.Path]::GetFileName((Split-Path $folder))
        if ($inside) { $project.inside = $inside }
        $more = '--label', "akashos.folder=$folder", '--volume', "${folder}:/projects/$name",
            '--volume', "akashos-bridge-${id}:/bridge:ro", '--env', 'AKASH_PROJECTS'
        if ($repository) {
            $project.git_dir = '/git'
            $more += '--label', "akashos.repository=$repository", '--volume', "${repository}:/git:ro"
        }
        # Through the environment, because PowerShell 5.1 loses quotes on the command line.
        $env:AKASH_PROJECTS = ConvertTo-Json -Compress @($project)
    }
    $ports = if ($env:AKASH_PORT) { $env:AKASH_PORT } else { 7777..7786 }
    foreach ($port in $ports) {
        $problem = Invoke-Docker run --detach --name akashos --pull never `
            --network akashos --publish "127.0.0.1:${port}:7777" `
            --volume akashos-data:/data --volume akashos-keys:/keys `
            --tmpfs '/run/akash:noexec,nosuid,nodev,size=64m,mode=0700,uid=65532,gid=65532' `
            --read-only --cap-drop ALL --security-opt no-new-privileges `
            --memory 2g --memory-swap 2g --pids-limit 512 @more akashos
        if ($LASTEXITCODE -eq 0) { return $port }
        $null = Invoke-Docker rm --force akashos
        if ($problem -notmatch 'already allocated|already in use|ports are not available') {
            Stop-Unstarted $problem
        }
    }
    Stop-Because @"
Another program is using port $(@($ports)[0]), so AkashOS can't.
Close that program, or choose another port by setting AKASH_PORT.
"@
}

# Waits for a container until a command succeeds, or gives up with these words.
function Wait-UntilReady([string]$Container, [string]$Words, [scriptblock]$Ready) {
    for ($tries = 0; $tries -lt 60; $tries++) {
        $null = & $Ready
        if ($LASTEXITCODE -eq 0) { return }
        $running = Invoke-Docker container inspect --format '{{.State.Running}}' $Container
        if ($running -ne 'true') { break }
        Start-Sleep -Milliseconds 500
    }
    Stop-Because @"
$Words
This is the last thing it said:
$(Invoke-Docker logs --tail 5 $Container)
"@
}

$windowData = "$env:LOCALAPPDATA\AkashOS\Window"

# AkashOS only answers windows opened from here. This ticket lets one in. It works once and
# not for long, so it is asked for at the last moment and never shown. The browser isn't
# started with it either. It opens a page that only this person can read, and the page goes
# on to AkashOS.
function Get-Entry([string]$Url) {
    $ticket = Invoke-Docker exec akashos /akashd window-ticket
    if ($LASTEXITCODE -ne 0 -or $ticket -notmatch '^[A-Za-z0-9_-]+$') {
        Stop-Because @"
AkashOS is running, but it didn't let this window in.
Run akash.cmd stop, then akash.cmd again. Everything you pinned is kept.
"@
    }
    $page = "$windowData\AkashOS.html"
    try {
        $null = [IO.Directory]::CreateDirectory($windowData)
        [IO.File]::WriteAllText($page, "<!doctype html><title>AkashOS</title><script>location.replace(`"$Url/#enter=$ticket`")</script>")
    } catch {
        Stop-Because @"
AkashOS is running, but its window needs this file, and it couldn't be saved:
$page
Check that there is room and that you may write there. Then run akash.cmd again.
"@
    }
    ([Uri]$page).AbsoluteUri
}

# A window without tabs or an address bar. Chrome and its relatives can do that. It gets
# a profile of its own, so browser extensions can't read along. The other settings keep
# it that way: Edge would sign in by itself and bring them back, and all of them would
# download things that this window never uses.
$window = '--start-maximized', "--user-data-dir=`"$windowData`"",
    '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--disable-sync', '--disable-background-networking',
    '--disable-component-update', '--disable-features=msImplicitSignin,OptimizationHints'

function Open-Window([string]$Url) {
    foreach ($browser in 'chrome.exe', 'msedge.exe', 'brave.exe') {
        foreach ($hive in 'HKCU:', 'HKLM:') {
            $key = "$hive\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\$browser"
            $path = "$((Get-ItemProperty $key -ErrorAction SilentlyContinue).'(default)')".Trim('"')
            if (-not $path -or -not (Test-Path $path)) { continue }
            Start-Process $path -ArgumentList (@("--app=$(Get-Entry $Url)") + $window)
            return
        }
    }
    Start-Process (Get-Entry $Url)
}

$folder = $repository = ''
$Do = if ($args) { [string]$args[0] } else { 'start' }
if ($Do -notin 'start', 'stop') {
    if (-not $folders -or $Do -match '^(-|/\?)') {
        Write-Host $usage
        exit
    }
    # A path that ends in a backslash arrives with the quote that followed it.
    $folder = $Do.TrimEnd('"')
    if (-not [IO.Directory]::Exists($folder)) { Stop-Because "There is no folder called $folder." }
    $folder = (Get-RealPath ([IO.Path]::GetFullPath("$folder\"))).TrimEnd('\')
    $Do = 'start'
}

switch ($Do) {
    'start' {
        Confirm-Docker
        if ($folders) {
            $inUse = Get-Given folder
            if (-not $folder -or $folder -eq $inUse) { $folder = $inUse }
            if ($folder) {
                Confirm-Folder
                Find-Limits
                $id = Get-Id
                $repository = Find-Repository
            }
            if ($folder -ne $inUse -or $repository -ne (Get-Given repository)) { Confirm-Wish }
        }
        $before = Get-Image
        Build-Image
        if ($folder) { Build-Tools }
        $port = Get-RunningPort
        if (-not $port -or (Confirm-NewStart)) { $port = Start-Container } else { Set-Limits }
        $url = "http://127.0.0.1:$port"
        Wait-UntilReady akashos "AkashOS started but isn't answering." {
            & curl.exe --silent --fail --noproxy '*' --max-time 2 --output NUL "$url/api/health"
        }
        if ($before -and $before -ne (Get-Image)) { $null = Invoke-Docker image rm $before }
        if ($env:AKASH_NO_WINDOW) {
            Write-Host "`nAkashOS is ready. To open its window, run akash.cmd."
            Write-Host "To use another browser on this computer, open $url/#enter="
            Write-Host 'followed by what this prints: docker exec akashos /akashd window-ticket'
        } else {
            Open-Window $url
            Write-Host "`nAkashOS is open. To open its window again, run akash.cmd again."
        }
        Write-Host 'It keeps what you pinned when you close its window.'
        if ($folder) { Write-Host "Until you stop it, it can work in $folder" }
        Write-Host 'To stop it: akash.cmd stop'
    }
    'stop' {
        Confirm-Docker
        Remove-Containers
        Write-Host 'AkashOS has stopped. Everything you pinned is kept for next time.'
    }
}
