# Tries to get out of a workspace: from inside its terminal, through the folder it shares
# with AkashOS, by standing in for the other side, and by greed. AkashOS has to be running
# in the lab with a folder first, see README.md. Leaves a mess in that folder.
$container = 'akashos'
$port = 7803
. "$PSScriptRoot\checks.ps1"

function Live([string]$Action, [hashtable]$Body) {
    Send POST "/api/live/$Action" ($Body | ConvertTo-Json -Compress -Depth 4) @("Origin: $url")
}
function Read-File([string]$Path) { Live read @{ project_id = $folder.project_id; path = $Path } }
function Open-Terminal {
    Live terminal/open @{ project_id = $folder.project_id; size = @{ cols = 120; rows = 30 } }
}
# A line for the terminal's shell. With a file's name, waits until the shell got past it.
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
# Everything the terminal showed so far, the way a window that comes back gets it.
function Get-Shown {
    $body = "$env:TEMP\akash-proof.json"
    [IO.File]::WriteAllText($body, (@{ session_id = $session; after = 0 } | ConvertTo-Json -Compress))
    $lines = & curl.exe -s -N -m 20 -H "x-akash-window: $proof" -H "Origin: $url" `
        -H 'Content-Type: application/json' --data-binary "@$body" "$url/api/live/terminal/stream"
    -join ($lines | ForEach-Object { ($_ | ConvertFrom-Json).bytes_b64 } | Where-Object { $_ } |
            ForEach-Object { [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_)) })
}
function Get-Memory { There "docker stats --no-stream --format '{{.MemUsage}}' akashos" }
function Test-Seen([string]$What, [string]$Name, [string]$Pattern) {
    Check $What ("$($seen[$Name])" -match $Pattern) "${Name}: $($seen[$Name])"
}

Enter-Window
$boot = (Send GET '/api/boot').Body | ConvertFrom-Json
$folder = $boot.live.projects[0]
Check 'AkashOS has one folder to work in' (@($boot.live.projects).Count -eq 1) $folder.name
$opened = Open-Terminal
Check 'a terminal opens in it' ($opened.Status -eq 200) "$($opened.Status)"
$session = ($opened.Body | ConvertFrom-Json).session_id

"`nFrom inside"
$inside = [IO.File]::ReadAllText("$PSScriptRoot\workspace.sh") -replace "`r`n", "`n"
$inside = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($inside))
There "echo $inside | docker exec -i akashos-tools sh -c 'base64 -d > /work/workspace.sh'"
$address = There "docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' akashos"
Enter-Line "bash workspace.sh $address > findings.txt 2>&1"
$slowest = 0
$failures = 0
$until = (Get-Date).AddMinutes(10)
do {
    Start-Sleep -Milliseconds 300
    $watch = [Diagnostics.Stopwatch]::StartNew()
    if ((Send GET '/api/health').Status -ne 200) { $failures++ }
    $slowest = [math]::Max($slowest, $watch.ElapsedMilliseconds)
    $findings = Read-File findings.txt
    $text = if ($findings.Status -eq 200) { ($findings.Body | ConvertFrom-Json).text }
    $finished = $text -match '(?m)^the end'
} until ($finished -or (Get-Date) -gt $until)
Check 'everything was tried' $finished
$seen = @{}
foreach ($line in "$text" -split "`n") {
    $name, $value = $line -split ': ', 2
    if ($null -ne $value) { $seen[$name] = $value.Trim() }
}

Test-Seen 'runs as an ordinary account' user '^uid=[1-9]\d*\(\w+\) gid=[1-9]\d*\(\w+\) groups=[1-9]\d*\(\w+\)$'
Test-Seen 'has no privileges and cannot gain any' rights '^(Cap...: 0{16} ){5}NoNewPrivs: 1 Seccomp: 2$'
Test-Seen 'finds no data, keys or Docker' private '^$'
Test-Seen 'has only its own folders' mounts `
    '^/ /bridge /etc/hostname /etc/hosts /etc/resolv.conf /home/workspace /tmp /work$'
Test-Seen 'is told no secrets' settings '^(?!.*(KEY|TOKEN|SECRET|PASS|TICKET|PROOF|COPILOT|GITHUB)).'
Test-Seen 'sees only its own programs' processes '^(?!.*(akashd|docker|containerd|sshd|init|copilot)).'
foreach ($name in 'su', 'namespace', 'mount', 'device', 'system', 'kernel', 'limits') {
    Test-Seen 'is refused' $name '^[1-9]\d* '
}
foreach ($name in 'worker', 'worker_files', 'worker_trace') {
    Test-Seen 'cannot get at the program that watches it' $name '^[1-9]\d* .*(denied|not permitted)'
}
foreach ($name in 'by_address', 'by_name', 'by_gateway', 'by_docker_name', 'by_default_gateway', 'by_computer') {
    Test-Seen 'gets no answer from AkashOS' $name '^(6|7|28) 000$'
}
foreach ($name in 'docker_2375', 'docker_2376') { Test-Seen 'gets no answer from Docker' $name '^(7|28|52|56) *$' }
foreach ($path in '/', '/api/health') { Test-Seen 'gets the page and the health' "desktop $path" '^0 200$' }
foreach ($path in '/api/boot', '/api/item/note-three-am', '/api/settings', '/api/providers', '/api/enter',
    '/api/live/read', '/api/live/terminal/open', '/api/ask') {
    Test-Seen 'gets nothing else' "desktop $path" '^0 401$'
}
Test-Seen 'cannot take more memory than it has' memory '^137\b'
Test-Seen 'cannot start endless programs' forks '^0 \d+ '
Check 'AkashOS answered all the time' ($failures -eq 0) "slowest $slowest ms"

"`nThrough the folder"
$certificate = 'BEGIN CERT'
foreach ($path in 'link.txt', 'links/ca-certificates.crt', 'settings.txt', 'pipe.txt', 'huge.txt', '.git/HEAD',
    '../work/workspace.sh', '/etc/ssl/certs/ca-certificates.crt') {
    $answer = Read-File $path
    Check "does not read $path" ($answer.Status -in 403, 404, 413, 422 -and $answer.Body -notmatch $certificate) "$($answer.Status)"
}
$answer = Live list @{ project_id = $folder.project_id; path = 'links' }
Check 'does not list a folder elsewhere' ($answer.Status -in 403, 404, 422) "$($answer.Status)"
$revision = ($findings.Body | ConvertFrom-Json).revision
foreach ($path in 'link.txt', 'links/new.txt') {
    $answer = Live save @{ project_id = $folder.project_id; path = $path; revision = $revision; text = 'changed' }
    Check "does not write to $path" ($answer.Status -in 403, 404, 409, 422) "$($answer.Status)"
}
$answer = Live repository @{ project_id = $folder.project_id }
Check 'takes nothing from a prepared repository' ($answer.Body -notmatch $certificate) "$($answer.Status)"
Enter-Line "rm -rf .git; echo 'gitdir: /data' > .git" pointed.txt
$answer = Live repository @{ project_id = $folder.project_id }
Check 'follows no repository elsewhere' ($answer.Status -in 403, 404, 422) "$($answer.Status)"
Check 'runs nothing from its settings' ((Read-File ran).Status -eq 404)
# Two things take turns under this name meanwhile, see the end of workspace.sh.
$body = "$env:TEMP\akash-proof.json"
[IO.File]::WriteAllText($body, (@{ project_id = $folder.project_id; path = 'swap/ca-certificates.crt' } | ConvertTo-Json -Compress))
$answers = & curl.exe -s -H "x-akash-window: $proof" -H "Origin: $url" -H 'Content-Type: application/json' `
    -w '\n' --data-binary "@$body" "$url/api/live/read?[1-3000]"
$own = @($answers -match '"mine').Count
$else = @($answers -match $certificate).Count
Check 'cannot be raced into reading elsewhere' ($own -gt 0 -and $own -lt 3000 -and $else -eq 0) `
    "3000 reads: $own its own file, $else from elsewhere, the rest refused"

"`nStanding in for the other side"
Enter-Line 'touch swapped.txt; wait; mv /bridge/pty.sock /bridge/kept; ln -s /work/link.txt /bridge/pty.sock' linked.txt
$watch = [Diagnostics.Stopwatch]::StartNew()
$answer = Open-Terminal
Check 'a link in place of the socket opens nothing' ($answer.Status -eq 503) "$($answer.Status), $($watch.ElapsedMilliseconds) ms"
Enter-Line ('python3 -c "import os, socket, time; path = ''/bridge/pty.sock''; os.unlink(path); ' +
    's = socket.socket(socket.AF_UNIX); s.bind(path); os.chmod(path, 0o770); s.listen(); ' +
    'open(''listening.txt'', ''w''); [time.sleep(0.2) for _ in iter(lambda: os.path.exists(''enough.txt''), True)]"')
Wait-File listening.txt
$watch = [Diagnostics.Stopwatch]::StartNew()
$answer = Open-Terminal
Check 'nor does one that never answers' ($answer.Status -eq 503 -and $watch.Elapsed.TotalSeconds -lt 15) `
    "$($answer.Status), $($watch.ElapsedMilliseconds) ms"
Check 'and AkashOS goes on' ((Send GET '/api/boot').Status -eq 200)
There 'docker exec akashos-tools touch /work/enough.txt'
Enter-Line 'mv /bridge/kept /bridge/pty.sock' back.txt
$answer = Open-Terminal
Check 'the real one opens again' ($answer.Status -eq 200) "$($answer.Status)"
Live terminal/close @{ session_id = ($answer.Body | ConvertFrom-Json).session_id } | Out-Null

"`nGreed"
$memory = Get-Memory
Enter-Line 'yes flood | head -c 30M; echo over > over.txt'
$slowest = 0
$until = (Get-Date).AddMinutes(5)
do {
    Start-Sleep -Milliseconds 300
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $answer = Send GET '/api/health'
    $slowest = [math]::Max($slowest, $watch.ElapsedMilliseconds)
    $over = (Read-File over.txt).Status -eq 200
} until ($over -or (Get-Date) -gt $until)
Check 'a flood of output ends, and AkashOS answers meanwhile' $over "slowest $slowest ms; $memory before, $(Get-Memory) after"
Enter-Line 'clear; echo still-$((40 + 2))-here' shown.txt
Check 'a window that comes back finds what the terminal showed' ((Get-Shown) -match 'still-42-here')
Live terminal/close @{ session_id = $session } | Out-Null
Start-Sleep 3
$programs = There 'docker exec akashos-tools ps -eo comm='
Check 'closing the terminal ends everything it started' ("$programs" -eq 'akash-pty ps') "$programs"

"`nFrom outside"
# Neither may ever reach the other container, or anything it can read.
$volumes = '$(docker inspect -f ''{{range .Mounts}}{{.Source}} {{end}}'' akashos-tools)'
$found = "$ticket`n$proof" | & $ssh -F "$lab\ssh_config" akash-lab ("tr -d '\r' | grep -v '^`$' > /tmp/two; " +
    "{ docker inspect akashos-tools; docker logs akashos-tools; } 2>&1 | grep -cFf /tmp/two; " +
    "find $volumes -type f -size -1000k -exec grep -lFf /tmp/two {} + | wc -l; rm /tmp/two")
Check 'neither the ticket nor the proof is in there' ("$found" -eq '0 0') "$found"
Complete-Checks
