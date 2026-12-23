# The container on a PC that can't run Docker

The PC this was built on has virtualization turned off and no admin rights, so Docker
can't run on it. Here a small Linux computer with the real Docker Engine runs in QEMU,
which translates every instruction in software. Windows reaches it at `127.0.0.1`.

From the repository's folder, this builds the current source, starts it at
<http://127.0.0.1:7803> and opens its window:

```powershell
powershell -ExecutionPolicy Bypass -File crates\akashd\lab\lab.ps1
```

Add `stop` to stop AkashOS, or `off` to shut the emulated computer down as well: it takes
over 5 GB of this PC's memory while it runs. Pins and settings are kept, and so is
everything compiled so far if it is shut down during a build. Once the emulated computer
is ready, `lab.ps1` runs the same `akash.cmd` as everyone else, with only the port and
Docker's address changed.

`prove.ps1`, started the same way while AkashOS runs, checks the image that `lab.ps1`
built: size, start, privileges, how a window gets in, the surface, requests from other
websites and from other containers, pictures, pins through a restart, a sudden kill and a
new container, and what ends up in the log. It uses a container, networks and volumes of
its own and removes them. It needs the internet: it fetches busybox to play the other
container, asks Anthropic about a made-up key and GitHub for a sign-in code that nobody
will use.

## Opening it in another browser

A window gets in with a ticket, which works once, for a minute or two. `lab.ps1` gives
one to the window it opens. This prints one for any other browser:

```powershell
ssh -F D:\akash-build\lab\ssh_config akash-lab docker exec akashos /akashd window-ticket
```

Open `http://127.0.0.1:7803/#enter=` with the ticket after it. A script trades the ticket
for a proof and sends that with every request, as `Enter-Window` and `Send` in `checks.ps1`
do. After a restart of AkashOS, both need a new ticket.

## What is emulated

| Part | Where it runs |
| --- | --- |
| Linux, Docker Engine, the build, `akashd` in its container | Emulated, many times slower than this PC |
| Docker's command line, the ssh tunnel, the browser | Directly on Windows |

A time measured inside says what this lab does, not what an ordinary computer does.

## Setting it up again

Everything lives in `D:\akash-build`. No admin rights are needed.

1. Get [QEMU for Windows](https://qemu.weilnetz.de/w64/) (11.2.0 was used) and compare it
   with the `.sha512` file next to it. Unpack it, don't install it:
   `& 'C:\Program Files\7-Zip\7z.exe' x <file> -oD:\akash-build\qemu`
2. Get [Alpine's mini root filesystem](https://alpinelinux.org/downloads/) (3.25.1, x86_64).
   It becomes a WSL1 distro that only makes the disk:
   `wsl --import akash-build D:\akash-build\wsl\akash-build <file> --version 1`
3. Put [`docker.exe`](https://download.docker.com/win/static/stable/x86_64/) (29.10.2) in
   `D:\akash-build\docker-cli`, and [buildx](https://github.com/docker/buildx/releases)
   (0.39.1) in `config\cli-plugins\docker-buildx.exe` below that.
4. Make the key and the ssh settings, then the disk:

   ```powershell
   $lab = 'D:\akash-build\lab'
   New-Item -ItemType Directory -Force $lab
   cmd /c "ssh-keygen -q -t ed25519 -N """" -C akash-lab -f $lab\id_ed25519"
   Copy-Item crates\akashd\lab\ssh_config $lab
   wsl -d akash-build --cd "$PWD\crates\akashd\lab" -e sh disk.sh /mnt/d/akash-build/lab
   ```

## Removing it

Run `lab.ps1 off`, then `wsl --unregister akash-build`, then delete `dl`, `docker-cli`,
`lab`, `qemu` and `target-system` in `D:\akash-build`. Nothing else was registered or
installed. The other folders there belong to other parts of the project, and the virtual
machine in `vm/` can be running from `qemu` too: check before you delete that one.
