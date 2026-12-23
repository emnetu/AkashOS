# Tries to get out of a workspace: from inside its terminal, through the folder it shares
# with AkashOS, by standing in for the other side, and by greed. Starts AkashOS with a new
# folder of its own for that. Replaces the AkashOS on port 7803 and keeps what is pinned.
. "$PSScriptRoot\person.ps1"

function Get-Memory { There "docker stats --no-stream --format '{{.MemUsage}}' akashos" }
function Test-Seen([string]$What, [string]$Name, [string]$Pattern) {
    Check $What ("$($seen[$Name])" -match $Pattern) "${Name}: $($seen[$Name])"
}

Initialize-Person
Outside 'cd AkashOS; ./akash stop </dev/null; rm -rf ~/play; mkdir ~/play' | Out-Null
Open-Folder /home/person/play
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
Enter-Line 'touch swapped.txt; bash workspace.sh link; bash workspace.sh listener'
Wait-File link.set
$watch = [Diagnostics.Stopwatch]::StartNew()
$answer = Open-Terminal
Check 'a link in place of the socket opens nothing' ($answer.Status -eq 503) "$($answer.Status), $($watch.ElapsedMilliseconds) ms"
There 'docker exec akashos-tools touch /work/link.end'
Wait-File listener.set
$watch = [Diagnostics.Stopwatch]::StartNew()
$answer = Open-Terminal
Check 'nor does one that never answers' ($answer.Status -eq 503 -and $watch.Elapsed.TotalSeconds -lt 15) `
    "$($answer.Status), $($watch.ElapsedMilliseconds) ms"
Check 'and AkashOS goes on' ((Send GET '/api/boot').Status -eq 200)
There 'docker exec akashos-tools touch /work/listener.end'
$watch = [Diagnostics.Stopwatch]::StartNew()
do { $answer = Open-Terminal } until ($answer.Status -eq 200 -or $watch.Elapsed.TotalSeconds -gt 30)
Check 'and then the real one is back by itself' ($answer.Status -eq 200) "$($answer.Status), $($watch.ElapsedMilliseconds) ms"
Live terminal/close @{ session_id = ($answer.Body | ConvertFrom-Json).session_id } | Out-Null

"`nGreed"
$memory = Get-Memory
Enter-Line 'yes flood | head -c 5M; echo over > over.txt'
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
Check 'a window that comes back finds what the terminal showed' (@((Get-Shown) -match 'still-42-here').Count -eq 1)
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
