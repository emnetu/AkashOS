# A person's own folder in AkashOS: whose files are whose, whether Git goes on working for
# them outside, and what is still there after a restart. The folder has to be inside the
# lab's computer, so an ordinary account starts AkashOS there, from the last commit.
# Replaces the AkashOS on port 7803 and keeps what is pinned.
. "$PSScriptRoot\person.ps1"
$clients = '/home/person/clients'
$garden = "$clients/garden"
$plans = '/home/person/plans'

function Start-Terminal {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $answer = Open-Terminal
    $script:seconds = '{0:n1}' -f $watch.Elapsed.TotalSeconds
    if ($answer.Status -ne 200) { Check 'a terminal opens' $false "$($answer.Status): $($answer.Body)" }
    $script:session = ($answer.Body | ConvertFrom-Json).session_id
}
function Close-Terminal { Live terminal/close @{ session_id = $session } | Out-Null }
function Save-File([string]$Path, [string]$Text) {
    $now = (Read-File $Path).Body | ConvertFrom-Json
    $answer = Live save @{ project_id = $folder.project_id; path = $Path; revision = $now.revision; text = $Text }
    Check "$Path is saved" ($answer.Status -eq 200) "$($answer.Status)"
}
# What the window shows for 'What did I change'.
function Get-Changes { (Live diff @{ project_id = $folder.project_id; comparison = @{ kind = 'working' } }).Body }
function Get-Places { ((Send GET '/api/world').Body | ConvertFrom-Json).places }
# Every name in the folder with its owner and permissions.
function Get-Rights { (Outside "cd $garden; find . -exec stat -c '%U:%G %a %n' {} + | sort") -join "`n" }

Enter-Window
$pins = @((Get-Boot).canvas).Count
Initialize-Person
Outside 'cd AkashOS; ./akash stop </dev/null' | Out-Null
Outside @"
rm -rf $clients; mkdir -p $garden; cd $garden; git init -q -b main
git config user.name Person; git config user.email person@example.com
printf 'first\nsecond\n' > notes.txt
printf '#!/bin/sh\necho watering\n' > water.sh; chmod 750 water.sh
git add .; git commit -q -m 'First notes'
"@
$rights = Get-Rights

"`nAn ordinary person's repository"
Open-Folder $garden
$users = There "docker inspect -f '{{.Config.User}}' akashos akashos-tools"
Check 'AkashOS and its tools run as its owner' ("$users" -eq '1000:1000 1000:1000') "$users"
Check 'starting changed nothing in it' ((Get-Rights) -ceq $rights)
Check 'the window finds it' ($folder.name -eq 'garden') $folder.name
Check 'what was pinned is there' (@((Get-Boot).canvas).Count -eq $pins) "$pins"

"`nWhat AkashOS changes"
Save-File notes.txt "first`nchanged in the window`n"
Save-File water.sh "#!/bin/sh`necho watering slowly`n"
$answer = Live create @{ project_id = $folder.project_id; path = 'window.txt'; text = "new`n" }
Check 'window.txt is created' ($answer.Status -eq 200) "$($answer.Status)"
Start-Terminal
Enter-Line 'id -u' terminal.txt
$rights = Outside "cd $garden; stat -c '%U:%G %a %n' notes.txt terminal.txt water.sh window.txt"
Check 'belongs to the person, as before' (@($rights -match '^person:person 6').Count -eq 3 -and
    $rights -contains 'person:person 750 water.sh') "$rights"
$status = Outside "cd $garden; git status --porcelain 2>&1"
Check 'git status works for them outside' ("$status" -ceq ' M notes.txt  M water.sh ?? terminal.txt ?? window.txt') "$status"
$changes = Get-Changes
Check 'and the window shows the same' ($changes -match 'changed in the window' -and
    (($changes | ConvertFrom-Json).files.path -join ' ') -ceq 'notes.txt terminal.txt water.sh window.txt')

"`nAfter a restart"
Outside 'cd AkashOS; ./akash stop </dev/null' | Out-Null
Open-Folder $garden
Check 'the window still shows what changed' ((Get-Changes) -ceq $changes)
There 'docker kill akashos' | Out-Null
Open-Folder $garden
Check 'after a sudden end too' ((Get-Changes) -ceq $changes)
$now = (Read-File notes.txt).Body | ConvertFrom-Json
$answer = Live undo @{ project_id = $folder.project_id; path = 'notes.txt'; revision = $now.revision }
Check 'what was saved before can still be taken back' (
    ($answer.Body | ConvertFrom-Json).text -ceq "first`nsecond`n") "$($answer.Status)"
$status = Outside "cd $garden; git status --porcelain 2>&1"
Check 'which Git outside sees as well' ("$status" -ceq ' M water.sh ?? terminal.txt ?? window.txt') "$status"

"`nA commit in the terminal"
Start-Terminal
Enter-Line "git add -A && git commit -q -m 'From the terminal'" committed.txt
$found = Outside "cd $garden; git log --format=%s; git fsck 2>&1; find . ! -user person"
Check 'is there outside, and everything is theirs' ("$found" -ceq 'From the terminal First notes') "$found"
Close-Terminal

"`nGoing back to an earlier state of all of it"
# Every file, folder and link with its content, owner and permissions. What Git stores is
# compared by what Git says about it, because it may keep the same in another way.
function Get-State {
    (Outside @"
cd $garden
git status --porcelain; git stash list; git log --all --format='%H %s' | sort
git branch --format='%(refname) %(objectname)'; git fsck 2>&1 | grep -v dangling
find . -path ./.git -prune -o -type f -exec sha256sum {} + | sort -k2
find . -path ./.git -prune -o -exec stat -c '%U:%G %a %F %n' {} + | sort
find . -type l -exec readlink {} +; find . ! -user person
"@) -join "`n"
}
# The newest one that AkashOS saved for this reason.
function Get-Saved([string]$Note) {
    $all = (Live checkpoints @{ project_id = $folder.project_id }).Body | ConvertFrom-Json
    $all | Where-Object note -eq $Note | Select-Object -First 1
}
# What the window shows before it asks, and what it sends after a yes.
function Get-Way([string]$To) {
    $wish = @{ project_id = $folder.project_id; to = $To; scope = 'files_and_history' }
    (Live checkpoints/preview $wish).Body | ConvertFrom-Json
}
function Move-Back([string]$To) {
    $wish = @{ project_id = $folder.project_id; to = $To; scope = 'files_and_history' }
    Live checkpoints/restore ($wish + @{ seen = (Get-Way $To).seen })
}
function Compare-State([string]$What, $Answer, [string]$Wanted) {
    $is = Get-State
    $files = if ($Answer.Status -eq 200) { "$(($Answer.Body | ConvertFrom-Json).files) files" } else { "status $($Answer.Status)" }
    Check $What ($Answer.Status -eq 200 -and $is -ceq $Wanted) $files
    if ($is -cne $Wanted) { Compare-Object ($Wanted -split "`n") ($is -split "`n") | Select-Object -First 12 | Out-String }
}

Outside @"
cd $garden; mkdir -p 'two words/deep' empty; ln -s notes.txt latest; git branch idea
echo .env > .gitignore; echo DEPTH=3 > .env; chmod 600 .env; echo deep > 'two words/deep/a.txt'
head -c 3000000 /dev/urandom > large.bin; echo third >> notes.txt
"@
$good = Get-State
Start-Terminal
$saved = Get-Saved 'Before a terminal opened'
Check 'a terminal opens when all of it is saved' ($saved.covers.what -eq 'project' -and
    $saved.covers.not_saved_count -eq 0) "$($saved.covers.files) files, $($saved.covers.bytes) bytes, $seconds s"
Check 'which changes nothing in it' ((Get-State) -ceq $good)
Enter-Line ("rm -rf 'two words' empty water.sh latest; git reset -q --hard HEAD~1; git branch -D idea; " +
    "git clean -fdxq; git commit -q --allow-empty -m Mistake; echo wrong > notes.txt; chmod 666 notes.txt") broken.txt
$broken = Get-State
$way = Get-Way $saved.id
Check 'after a mistake in there the window lists what would happen' ($broken -cne $good -and
    $way.comes_back.entries.path -contains 'two words/' -and $way.changes_back.entries.path -contains 'notes.txt' -and
    $way.goes_away.entries.path -contains 'broken.txt' -and $way.history_changed -and $way.blocked_count -eq 0) (
    '{0} come back, {1} change back, {2} go away' -f $way.comes_back.files, $way.changes_back.files, $way.goes_away.files)
$answer = Move-Back $saved.id
Check 'it waits until the terminal is closed' ($answer.Status -eq 409 -and (Get-State) -ceq $broken) "$($answer.Status)"
Close-Terminal
$answer = Move-Back $saved.id
Compare-State 'then everything is as it was, and theirs' $answer $good
$undo = ($answer.Body | ConvertFrom-Json).undo
Outside 'cd AkashOS; ./akash stop </dev/null' | Out-Null
Open-Folder $garden
Compare-State 'which can be undone, also after a restart' (Move-Back $undo) $broken
Compare-State 'and done again' (Move-Back $saved.id) $good

"`nAfter a terminal that destroyed everything"
Start-Terminal
$saved = Get-Saved 'Before a terminal opened'
Enter-Line 'git reset --hard; git clean -fdx; rm -rf .git; find . -mindepth 1 -delete' gone.txt
$left = Outside "cd $garden; find . -mindepth 1"
Check 'nothing of it is left' ("$left" -ceq './gone.txt') "$left"
Close-Terminal
Compare-State 'it comes back, every file and the whole history' (Move-Back $saved.id) $good
Outside "cd $garden; echo fourth >> notes.txt; git add -A; git commit -q -m 'And on it goes'" | Out-Null
$found = Outside "cd $garden; git log --format=%s; git fsck 2>&1 | grep -v dangling; git status --porcelain"
Check 'and they can go on working' ("$found" -ceq 'And on it goes From the terminal First notes') "$found"

"`nAnother folder with the same name"
$places = @($folder.place)
Get-Places | Out-Null
Outside "mkdir -p $plans/garden"
Open-Folder "$plans/garden"
$places += $folder.place
$hints = @(Get-Places | Where-Object name -eq 'garden').hint
Check 'both say where they lie' ("$hints" -ceq 'clients plans') "$hints"

"`nA linked worktree"
Outside "cd $garden; git worktree add -q ../spring"
Open-Folder "$clients/spring"
$places += $folder.place
Check 'asks before it reads the history elsewhere' ("$said" -match 'also read the Git history of this folder')
Save-File notes.txt "first`nin spring`n"
Check 'the window shows what changed in it' ((Get-Changes) -match 'in spring')
$answer = (Live repository @{ project_id = $folder.project_id }).Body | ConvertFrom-Json
Check 'on its own branch, with its history' ($answer.branch -eq 'spring' -and
    ($answer.commits.subject -join ', ') -ceq 'And on it goes, From the terminal, First notes') (
    "$($answer.branch): $($answer.commits.subject -join ', ')")
$status = Outside "cd $clients/spring; git status --porcelain 2>&1"
Check 'and so does Git outside' ("$status" -ceq ' M notes.txt') "$status"

"`nWithout a folder again"
$said = Outside "cd AkashOS; ./akash stop </dev/null; AKASH_PORT=$port AKASH_NO_WINDOW=1 ./akash </dev/null 2>&1"
Enter-Window
$boot = Get-Boot
Check 'AkashOS starts without it' ($boot -and @($boot.live.projects).Count -eq 0) "$($said | Select-Object -Last 1)"
$owners = There 'cd /var/lib/docker/volumes; stat -c %u:%g akashos-data/_data akashos-keys/_data'
Check 'as its usual account' ("$owners" -eq '65532:65532 65532:65532') "$owners"
Check 'with everything pinned' (@($boot.canvas).Count -eq $pins) "$pins"
foreach ($place in $places) { Send DELETE "/api/world/place/$place" | Out-Null }
$left = @(Get-Places | Where-Object id -in $places).Count
Check 'and the places of these folders can be taken away' ($left -eq 0) "$left left"
foreach ($path in $garden, "$plans/garden", "$clients/spring") {
    There "docker volume rm `$(docker volume ls -q --filter label=akashos.folder=$path)" | Out-Null
}
There "rm -rf $clients $plans"
Complete-Checks
