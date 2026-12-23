# Exercises the built image over HTTP and checks what a person relies on. Run lab.ps1
# first. Uses its own container, volumes and port, and removes them afterwards.
$container = 'akashos-proof'
$port = 7804
. "$PSScriptRoot\checks.ps1"

$run = "docker run -d --name akashos-proof --pull never --network akashos-proof -p 127.0.0.1:${port}:7777 " +
    '-v akashos-proof-data:/data -v akashos-proof-keys:/keys ' +
    '--tmpfs /run/akash:noexec,nosuid,nodev,size=64m,mode=0700,uid=65532,gid=65532 ' +
    '--read-only --cap-drop ALL --security-opt no-new-privileges ' +
    '--memory 2g --memory-swap 2g --pids-limit 512 akashos'
$ready = "until wget -q -O /dev/null $url/api/health 2>/dev/null; do :; done"
$clean = 'docker rm -f akashos-proof; docker volume rm akashos-proof-data akashos-proof-keys; ' +
    'docker network rm akashos-proof akashos-neighbour'
$busybox = 'busybox:1.37.0-musl@sha256:ab3c17bffe320906cb217e1ef8d840a2c188a4a133b53216f6f10acb6360981d'

There "$clean" 2>&1 | Out-Null
There "docker network create akashos-proof; docker network create akashos-neighbour; docker pull -q $busybox" | Out-Null
$tunnel = Start-Process $ssh -PassThru -WindowStyle Hidden -ArgumentList `
    '-N', '-o', 'ExitOnForwardFailure=yes', '-L', "127.0.0.1:${port}:127.0.0.1:${port}",
    '-F', "$lab\ssh_config", 'akash-lab'
try {
    'The image'
    $image = There "docker image inspect -f '{{.Id}} {{.Config.User}}' akashos"
    $id, $user = "$image" -split ' '
    Check 'built and present' ($id -like 'sha256:*') $id.Substring(0, 19)
    Check 'not root' ($user -eq '65532:65532') $user
    # Measured here, because what docker calls the size depends on how it stores images.
    # Copilot is everything in /usr and /lib, and by far the biggest layer.
    There 'docker create --name akashos-proof akashos >/dev/null'
    $sizes = There ('docker export akashos-proof | tar -tv | awk ''{ all += $3 } $6 ~ /^(usr|lib)/ { cli += $3 } END { print all; print cli + 0 }'';' +
        'docker save akashos | tar -tv | awk ''{ all += $3 } $3 + 0 > cli { cli = $3 } END { print all; print cli }'';' +
        'docker rm -v akashos-proof >/dev/null')
    $all, $cli, $packed, $packedCli = $sizes | ForEach-Object { [long]$_ / 1e6 }
    Check 'small, apart from Copilot' ($all - $cli -lt 60) ('{0:n1} MB unpacked, {1:n1} MB compressed' -f ($all - $cli), ($packed - $packedCli))
    Check 'and Copilot is in it' ($cli -gt 100) ('{0:n1} MB unpacked, {1:n1} MB compressed in all' -f $all, $packed)

    'The first start'
    # Timed inside the emulated computer, from asking docker to the first answer.
    $now = "cut -d' ' -f1 /proc/uptime"
    $took = There "s=`$($now); $run >/dev/null; $ready; e=`$($now); echo `$e `$s | awk '{print int((`$1 - `$2) * 1000)}'"
    Check 'answers' ([int]$took -gt 0) "$took ms after docker run, emulated"
    $status = There "grep -E '^(Uid|CapEff|NoNewPrivs)' /proc/`$(docker inspect -f '{{.State.Pid}}' akashos-proof)/status"
    Check 'runs without any privilege' ("$status" -match 'Uid:\s+65532' -and
        "$status" -match 'CapEff:\s+0+ ' -and "$status" -match 'NoNewPrivs:\s+1') ("$status" -replace '\s+', ' ')
    $shell = There 'docker exec akashos-proof /bin/sh -c true 2>&1'
    Check 'has no shell inside' ("$shell" -match 'no such file')
    # This container stands in for the one that akash.cmd started, so it has to be like it.
    $alike = There ("docker inspect -f '{{with .HostConfig}}{{.ReadonlyRootfs}} {{.CapDrop}} {{.SecurityOpt}} {{.Tmpfs}} " +
        "{{.Memory}} {{.MemorySwap}} {{.PidsLimit}}{{end}}' akashos-proof akashos")
    Check 'is set up like the one akash.cmd started' (@($alike).Count -eq 2 -and $alike[0] -eq $alike[1]) $alike[0]
    $refused = There 'timeout 20 docker run --rm -e AKASH_VESSEL=host akashos 2>&1'
    Check 'listens beyond its computer only in a container' ("$refused" -match "can't listen on")
    $until = (Get-Date).AddSeconds(15)
    while ((& curl.exe -s -m 2 "$url/api/health") -ne 'ok' -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 200 }

    'The window'
    $status = (Send GET '/api/boot').Status
    Check 'without one, nothing is told' ($status -eq 401) $status
    Enter-Window
    $status = (Send GET '/api/boot').Status
    Check 'a ticket opens it' ($proof -and $status -eq 200) $status
    $status = (Send POST '/api/enter' "{`"ticket`":`"$ticket`"}").Status
    Check 'and only once' ($status -eq 401) $status

    # An end-to-end test build can plant items. The one people get must not.
    $plant = Send PUT '/api/test/item' '{}'
    Check 'has no way to plant items' ($plant.Status -eq 404) $plant.Status

    'The surface'
    $page = Send GET '/'
    Check 'the page loads' ($page.Status -eq 200 -and $page.Body -match '<title>AkashOS')
    Check 'only its own scripts may run' ($page.Head -match "content-security-policy: .*'wasm-unsafe-eval' 'sha256-")
    $wasm = [regex]::Match($page.Body, '/akash-surface-[0-9a-f]+_bg\.wasm').Value
    $kind = & curl.exe -s -o NUL -w '%{http_code} %{content_type} %{size_download}' "$url$wasm"
    Check 'the program inside it loads' ($kind -like '200 application/wasm *') $kind

    'Other websites'
    $stranger = Send GET '/api/boot' '' @('Host: evil.example')
    Check 'a borrowed name is refused' ($stranger.Status -eq 403)
    $stranger = Send PUT '/api/settings' '{"name":"evil"}' @('Origin: https://evil.example')
    Check 'another page is refused' ($stranger.Status -eq 403)
    $stranger = Send OPTIONS '/api/settings' '' @('Origin: https://evil.example', 'Access-Control-Request-Method: PUT')
    Check 'and gets no permission to ask' ($stranger.Status -eq 403 -and $stranger.Head -notmatch 'access-control-allow')

    'Other containers'
    # A container that joins the network gets an answer, so silence for the others counts.
    $ip = There "docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' akashos-proof"
    function Read-From([string]$Network, [string]$Address) {
        "$(There ("docker run --rm --network $Network --add-host host.docker.internal:host-gateway $busybox " +
            "wget -q -T 4 -O - --header 'Host: 127.0.0.1:7777' http://$Address 2>&1"))"
    }
    $seen = Read-From 'akashos-proof' "${ip}:7777/api/health"
    Check 'one on its own network gets an answer' ($seen -eq 'ok') $seen
    # It borrows the name a browser would use, but it can't know a window's proof.
    $paths = '/', '/api/boot', '/api/item/note-three-am', '/api/settings', '/api/live/read', '/api/enter'
    $said = There ("docker run --rm --network akashos-proof $busybox sh -c 'for p in $paths; do " +
        "wget -S -T 4 -O /dev/null --header Host:127.0.0.1:7777 http://${ip}:7777`$p 2>&1 | grep -o -m 1 HTTP/.*; done'")
    $codes = @($said | ForEach-Object { ($_ -split ' ')[1] })
    Check 'and the empty page' ($codes[0] -eq '200') $codes[0]
    Check 'but is told nothing without a window' ($codes.Count -eq 6 -and "$($codes[1..5])" -match '^(401 ?)+$') "$($codes[1..5])"
    foreach ($network in 'bridge', 'akashos-neighbour') {
        foreach ($at in "${ip}:7777", "host.docker.internal:$port") {
            $seen = Read-From $network "$at/api/health"
            Check "one on $network gets none from $at" ($seen -match 'timed out|refused') $seen
        }
    }

    'The sample life'
    $null = Send GET '/api/boot?utc_offset_min=0'
    $photo = (Send GET '/api/item/media-moth-01').Body
    $blob = [regex]::Match($photo, '"blob":"([^"]+)"').Groups[1].Value
    $kind = & curl.exe -s -o NUL -w '%{http_code}' "$url/media/$blob"
    Check 'a picture needs a window' ($kind -eq '401') $kind
    $window = "x-akash-window: $proof"
    $kind = & curl.exe -s -o NUL -w '%{http_code} %{content_type} %{size_download}' -H $window "$url/media/$blob"
    Check 'and loads in one' ($kind -like '200 image/webp *') $kind
    $tag = [regex]::Match((& curl.exe -s -I -H $window "$url/media/$blob"), 'etag: (\S+)').Groups[1].Value.Replace('"', '\"')
    $again = & curl.exe -s -o NUL -w '%{http_code} %{size_download}' -H $window -H "If-None-Match: $tag" "$url/media/$blob"
    Check 'and is not sent twice' ($again -eq '304 0') $again
    foreach ($request in 'My photos', 'What needs me today?') {
        $answer = Send POST '/api/ask' "{`"ask`":{`"type`":`"request`",`"request`":`"$request`"}}"
        $steps = ($answer.Body.Trim() -split "`n" | ForEach-Object { ($_ | ConvertFrom-Json).type }) -join ' '
        Check "`"$request`" is answered with a view" ($steps -match '^thinking .*view done$') $steps
    }

    'Keeping things'
    $word = 'marmalade-lighthouse'
    $settings = "{`"onboarded`":true,`"name`":`"$word`",`"motion`":`"calm`"}"
    Check 'settings are saved' ((Send PUT '/api/settings' $settings).Status -eq 200)
    $todo = (Send GET '/api/item/todo-headcount').Body
    foreach ($pin in @('front', 2, 'todo', 'task', $todo), @('back', 1, 'media', 'lightbox', $photo)) {
        $id, $z, $card, $variant, $detail = $pin
        # An item comes with its relatives. The card wants only the item.
        $item = $detail.Substring(8, $detail.LastIndexOf(',"related":') - 8)
        $view = "{`"version`":1,`"id`":`"v-$id`",`"request`":`"$word`",`"title`":`"Pinned at the $id`",`"layout`":`"focus`"," +
            "`"cards`":[{`"id`":`"c1`",`"kind`":`"$card`",`"variant`":`"$variant`",`"items`":[$item]}]," +
            '"provenance":{"by":"local"},"created_ms":1798000000000}'
        $answer = Send PUT "/api/canvas/$id" "{`"id`":`"$id`",`"x`":40.5,`"y`":64,`"width`":420,`"z`":$z,`"view`":$view}"
        Check "a $card card is pinned at the $id" ($answer.Status -eq 200) $answer.Status
    }
    $done = Send POST '/api/item/todo-headcount/act' '{"action":"set_done","done":true}'
    Check 'the todo is finished' ($done.Status -eq 200) $done.Status
    $before = (Send GET '/api/boot').Body | ConvertFrom-Json
    Check 'both pins are there, back to front' (($before.canvas.id -join ' ') -eq 'back front')
    Check 'and the pinned todo shows as finished' ($before.canvas[1].view.cards[0].items[0].body.done -eq $true)
    function Test-Kept([string]$After) {
        $status = (Send GET '/api/boot').Status
        Enter-Window
        $now = (Send GET '/api/boot').Body | ConvertFrom-Json
        $same = ($now.settings, $now.canvas | ConvertTo-Json -Depth 20) -eq
            ($before.settings, $before.canvas | ConvertTo-Json -Depth 20)
        Check "all of it survives $After" ($same -and $now.canvas.Count -eq 2)
        Check 'but the window has to be opened again' ($status -eq 401) $status
    }
    There "docker restart akashos-proof >/dev/null; $ready"
    Test-Kept 'a restart'
    There "docker kill -s KILL akashos-proof >/dev/null; docker start akashos-proof >/dev/null; $ready"
    Test-Kept 'a sudden kill'

    'The outside world'
    # Being turned down for a made-up key proves that names and certificates work in there.
    $wrong = Send POST '/api/providers/claude/connect' "{`"method`":`"api_key`",`"key`":`"$word`"}"
    Check 'a provider is reached, and refuses a made-up key' ($wrong.Body -match 'Check your credentials') $wrong.Body
    # The container listens on 7777, but the browser has to come back to the port it knows.
    $started = (Send POST '/api/providers/gpt/connect' '{"method":"sign_in"}').Body
    Check 'signing in with ChatGPT comes back to this port' ($started -match "redirect_uri=http%3A%2F%2F127.0.0.1%3A$port%2Fauth%2Fcallback")
    $state = [regex]::Match($started, '[?&]state=([\w-]+)').Groups[1].Value
    $returned = Send GET "/auth/callback?state=$state&error=access_denied"
    Check 'and saying no there is understood' ($state -and $returned.Head -match '(?m)^location: /#connection-failed$') $returned.Status

    # Up to the code a person would type on GitHub, and no further.
    $started = (Send POST '/api/providers/copilot/connect' '{"method":"sign_in"}').Body
    $code = [regex]::Match($started, '"code":"([^"]+)"').Groups[1].Value
    Check 'Copilot answers with a code to type at GitHub' ($code -and $started -match 'https://github\.com/login/device') $(if (-not $code) { $started })

    'Saying goodbye'
    # The log covers everything above, and goes away with the container.
    $private = ($word, $state, $code, $ticket, $proof | Where-Object { $_ } | ForEach-Object { "-e '$_'" }) -join ' '
    $said = There "docker logs akashos-proof >/tmp/proof.log 2>&1; cat /tmp/proof.log; grep -c $private /tmp/proof.log"
    Check 'the log never repeats what a person wrote' ($said.Count -gt 3 -and $said[-1] -eq '0') "$($said.Count - 1) lines"
    $code = There "docker stop akashos-proof >/dev/null; docker inspect -f '{{.State.ExitCode}}' akashos-proof"
    Check 'stops cleanly when asked' ($code -eq '0') "exit $code"
    There "docker rm akashos-proof >/dev/null; $run >/dev/null; $ready"
    Test-Kept 'being moved to a new container'
} finally {
    There "$clean" 2>&1 | Out-Null
    Stop-Process -Id $tunnel.Id -ErrorAction SilentlyContinue
}
Complete-Checks
