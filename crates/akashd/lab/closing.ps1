# Whether closing a terminal ends everything that was started in it, however it was started,
# and whether ./akash stop always works. Starts AkashOS with a new folder of its own for
# that. Replaces the AkashOS on port 7803 and keeps what is pinned.
. "$PSScriptRoot\person.ps1"
$play = '/home/person/play'

# Counted from outside, because nothing can start inside once the limit is reached. Threads
# count too, and ended programs that nobody took away.
function Get-Count { [int](There "cat /sys/fs/cgroup/docker/$tools/pids.current") }
# Until no more programs come, for at most two minutes.
function Wait-Full {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $last = 0
    $still = 0
    do {
        Start-Sleep -Seconds 2
        $now = Get-Count
        if ($now -gt $last) { $still = 0 } else { $still++ }
        $last = $now
    } until ($still -ge 4 -or $now -ge $limit - 6 -or $watch.Elapsed.TotalSeconds -gt 120)
    $now
}
# Until only what was there at rest is left, for at most a minute.
function Wait-Rest([int]$Extra = 0) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do { $script:count = Get-Count } until ($count -le $rest + $Extra -or $watch.Elapsed.TotalSeconds -gt 60)
    $script:waited = '{0} left after {1:n1} s' -f ($count - $rest - $Extra), $watch.Elapsed.TotalSeconds
    $count -le $rest + $Extra
}
function Start-Terminal {
    $answer = Open-Terminal
    $script:session = if ($answer.Status -eq 200) { ($answer.Body | ConvertFrom-Json).session_id }
    $answer.Status
}
function Close-Terminal { (Live terminal/close @{ session_id = $session }).Status }
function Start-Folder {
    Open-Folder $play
    $script:tools = There 'docker inspect -f {{.Id}} akashos-tools'
    $script:limit = [int](There 'docker inspect -f {{.HostConfig.PidsLimit}} akashos-tools')
}

$script:turn = 0
function Test-Closing([string]$What, [int]$Expect, [string]$Line) {
    $script:turn++
    $status = Start-Terminal
    Enter-Line $Line "started-$turn.txt"
    Start-Sleep -Seconds 1
    $ran = @(There 'docker exec akashos-tools ps -eo args=' | Where-Object { $_ -match 'sleep 98\d' }).Count
    $closed = Close-Terminal
    $ended = Wait-Rest
    Check $What ($status -eq 200 -and $ran -ge $Expect -and $closed -eq 204 -and $ended) "$ran ran, $waited"
}

function Test-Stop([string]$What, [string]$Line) {
    $status = Start-Terminal
    Enter-Line $Line
    Start-Sleep -Seconds 10
    $many = Wait-Full
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $told = Outside 'cd AkashOS; ./akash stop </dev/null 2>&1; echo "exit $?"'
    $seconds = [int]$watch.Elapsed.TotalSeconds
    $left = There "docker ps -a --format '{{.Names}}' --filter name=akashos; ls -d /sys/fs/cgroup/docker/$tools 2>/dev/null"
    Check $What ($status -eq 200 -and "$told" -match 'exit 0$' -and -not $left) "$many programs, $seconds s$(if ($left) { ", left: $left" })"
    Start-Folder
    $status = Start-Terminal
    Check 'then it starts again and a terminal opens' ($status -eq 200) "$status"
    $null = Close-Terminal
}

Initialize-Person
Outside "cd AkashOS; ./akash stop </dev/null; rm -rf $play; mkdir $play" | Out-Null
Start-Folder
$null = Start-Terminal
$null = Close-Terminal
Start-Sleep -Seconds 10
$rest = Get-Count
"at rest: $rest, allowed: $limit"

"`nClosing a terminal ends"
Test-Closing 'an ordinary job' 1 'sleep 981 & :'
Test-Closing 'jobs that left the terminal' 3 'setsid sleep 982 & nohup sleep 983 >/dev/null 2>&1 & (setsid setsid sleep 984 &)'
Test-Closing 'a stopped one' 1 'sleep 985 & sleep 1; kill -STOP $!'
Test-Closing 'one that ignores being asked' 1 "(trap '' HUP TERM INT; sleep 986) & :"
Test-Closing 'one that starts another when it ends' 1 "setsid bash -c 'while :; do sleep 987; done' & disown"

$null = Start-Terminal
$other = $session
$with = (Get-Count) - $rest
$null = Start-Terminal
Enter-Line 'setsid sleep 988 & kill -9 $PPID'
Start-Sleep -Seconds 3
$ended = Wait-Rest $with
$session = $other
Enter-Line 'echo' 'still-here.txt'
Check 'what was started, also when the terminal itself is ended, and another one goes on' $ended $waited
$closed = Close-Terminal
Check 'the other one as well' ((Wait-Rest) -and $closed -eq 204) $waited

$null = Start-Terminal
Enter-Line "for i in `$(seq $($limit + 50)); do sleep 989 & done"
$many = Wait-Full
$closed = Close-Terminal
Check 'as many programs as are allowed' ((Wait-Rest) -and $closed -eq 204 -and $many -ge $limit - 6) "$many ran, $waited"

$null = Start-Terminal
Enter-Line ':(){ :|:& };:'
$many = Wait-Full
$closed = Close-Terminal
Check 'programs that multiply' ((Wait-Rest) -and $closed -eq 204 -and $many -ge $limit / 2) "$many ran, $waited"
$status = Start-Terminal
Check 'and a new one opens' ($status -eq 200) "$status"

Enter-Line 'setsid sleep 988 & sleep 989 &'
Start-Sleep -Seconds 2
There 'docker kill akashos' | Out-Null
Check 'what was started, when AkashOS itself ends suddenly' (Wait-Rest) $waited

"`n./akash stop works beside"
Start-Folder
Test-Stop '200 busy programs' 'for i in $(seq 200); do (while :; do :; done) & done'
Test-Stop 'programs that multiply' ':(){ :|:& };:'
Test-Stop 'as many busy programs as start in two minutes' "for i in `$(seq $($limit + 50)); do (while :; do :; done) & done 2>/dev/null"
Complete-Checks
