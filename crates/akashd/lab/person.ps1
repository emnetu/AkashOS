# An ordinary account of the lab's computer that starts AkashOS with a folder of its own,
# and what it then does in the window. For folder.ps1 and workspace.ps1.
$container = 'akashos'
$port = 7803
. "$PSScriptRoot\checks.ps1"

# Lines for a shell of the person's own, outside AkashOS.
function Outside([string]$Lines) {
    $Lines | & $ssh -F "$lab\ssh_config" akash-lab "tr -d '\r' | su -l person"
}

# Makes the account and gives it the source of the last commit. The files get the
# permissions that Docker sees when it builds from Windows, so both share a cache.
function Initialize-Person {
    There 'apk add -q git; id person >/dev/null 2>&1 || { adduser -D -u 1000 person; addgroup person docker; }'
    $source = "$env:TEMP\akash-source.tar"
    git archive "--output=$source" HEAD
    & "$env:SystemRoot\System32\OpenSSH\scp.exe" -q -F "$lab\ssh_config" $source akash-lab:/tmp/source.tar
    Remove-Item $source
    There ('cd /home/person; rm -rf AkashOS; mkdir AkashOS; tar -xf /tmp/source.tar -C AkashOS; ' +
        'rm /tmp/source.tar; chmod -R 755 AkashOS; chown -R person:person AkashOS')
}

# Starts AkashOS with a folder, the way the person would, and lets a window in.
function Open-Folder([string]$Path) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $script:said = Outside "cd AkashOS; echo yes | AKASH_FOLDERS=1 AKASH_PORT=$port AKASH_NO_WINDOW=1 ./akash $Path 2>&1"
    $seconds = [int]$watch.Elapsed.TotalSeconds
    $opened = "$said" -match "it can work in $Path "
    Check "./akash $Path" $opened $(if ($opened) { "$seconds s" } else { "$($said | Select-Object -Last 4)" })
    Enter-Window
    $script:folder = (Get-Boot).live.projects[0]
}
function Get-Boot { (Send GET '/api/boot').Body | ConvertFrom-Json }

function Live([string]$Action, [hashtable]$Body) {
    Send POST "/api/live/$Action" ($Body | ConvertTo-Json -Compress -Depth 4) @("Origin: $url")
}
function Read-File([string]$Path) { Live read @{ project_id = $folder.project_id; path = $Path } }
function Open-Terminal {
    Live terminal/open @{ project_id = $folder.project_id; size = @{ cols = 120; rows = 30 } }
}
# A line for the shell of the terminal $session. With a file's name, waits until the shell
# got past it.
function Enter-Line([string]$Line, [string]$Then) {
    if ($Then) { $Line += "; echo > $Then" }
    Live terminal/input @{ session_id = $session; input = "$Line`r" } | Out-Null
    if ($Then) { Wait-File $Then }
}
function Wait-File([string]$Path) {
    foreach ($try in 1..120) {
        if ((Read-File $Path).Status -eq 200) { return }
        Start-Sleep -Milliseconds 500
    }
    Check "the terminal got as far as $Path" $false
}
# What the terminal shows and what scrolled off, the way a window that comes back gets it.
function Get-Shown {
    $body = "$env:TEMP\akash-proof.json"
    $wanted = @{ terminals = @(@{ session_id = $session; after = 0 }) }
    [IO.File]::WriteAllText($body, ($wanted | ConvertTo-Json -Compress -Depth 4))
    $line = & curl.exe -s -N -m 5 -H "x-akash-window: $proof" -H "Origin: $url" `
        -H 'Content-Type: application/json' --data-binary "@$body" "$url/api/stream" | Select-Object -First 1
    $screen = $line | ConvertFrom-Json
    @($screen.scrollback) + @($screen.rows) | ForEach-Object { -join $_.runs.text }
}
