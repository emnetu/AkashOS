# What prove.ps1 and workspace.ps1 have in common. They say which $container and $port.
$lab = 'D:\akash-build\lab'
$ssh = "$env:SystemRoot\System32\OpenSSH\ssh.exe"
$url = "http://127.0.0.1:$port"
$failed = 0
$proof = ''

# No double quotes in here: Windows PowerShell 5.1 loses them on the way out.
function There([string]$Command) { & $ssh -F "$lab\ssh_config" akash-lab $Command }

function Check([string]$What, [bool]$Holds, [string]$Seen = '') {
    if (-not $Holds) { $script:failed++ }
    Write-Host ('{0}  {1}{2}' -f $(if ($Holds) { 'ok  ' } else { 'FAIL' }), $What, $(if ($Seen) { "  [$Seen]" }))
}

# Status, headers and body of one request, from the window if there is one.
function Send([string]$Method, [string]$Path, [string]$Body, [string[]]$Headers) {
    $more = @()
    if ($proof) { $more += '-H', "x-akash-window: $proof" }
    foreach ($header in $Headers) { $more += '-H', $header }
    if ($Body) {
        [IO.File]::WriteAllText("$env:TEMP\akash-proof.json", $Body)
        $more += '-H', 'Content-Type: application/json', '--data-binary', "@$env:TEMP\akash-proof.json"
    }
    $text = (& curl.exe -s -i -m 60 -X $Method @more "$url$Path") -join "`n"
    $head, $rest = $text -split "`n`n", 2
    [pscustomobject]@{ Status = [int]($head -split ' ')[1]; Head = $head; Body = $rest }
}

# What a window does first: trade the ticket in its address for a proof of its own.
function Enter-Window {
    $script:ticket = There "docker exec $container /akashd window-ticket"
    $script:proof = ''
    $answer = Send POST '/api/enter' "{`"ticket`":`"$ticket`"}"
    if ($answer.Status -eq 200) { $script:proof = ($answer.Body | ConvertFrom-Json).proof }
}

function Complete-Checks {
    Remove-Item "$env:TEMP\akash-proof.json" -ErrorAction SilentlyContinue
    if ($failed) { "`nDid not hold: $failed"; exit 1 }
    "`nEverything held."
}
