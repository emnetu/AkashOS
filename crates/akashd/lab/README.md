# The container on a PC without Docker

There is no Docker on the PC this was built on. Here a small Linux computer with the real
Docker Engine runs in QEMU, and Windows' own virtualization runs its programs at the PC's
speed. Where that is turned off, QEMU translates every instruction in software, which takes
many times longer. Windows reaches it at `127.0.0.1`.

A WSL2 machine starts in seconds too, but its Linux on this PC is 5.4.72 with cgroup v1. That
is too old for a folder, and `wsl --update` would change every WSL2 machine here.

From the repository's folder, this builds the current source, starts it at
<http://127.0.0.1:7803> and opens its window:

```powershell
powershell -ExecutionPolicy Bypass -File crates\akashd\lab\lab.ps1
```

Add `on` to start only the virtual computer, `stop` to stop AkashOS, or `off` to shut the
virtual computer down as well: it takes up to 6 GB of this PC's memory while it runs. Pins
and settings are kept, and so is everything compiled so far if it is shut down during a
build. Once the virtual computer is ready, `lab.ps1` runs the same `akash.cmd` as everyone
else, with only the port and Docker's address changed.

`prove.ps1`, started the same way while AkashOS runs, checks the image that `lab.ps1`
built: size, start, privileges, how a window gets in, the surface, requests from other
websites and from other containers, pictures, pins through a restart, a sudden kill and a
new container, and what ends up in the log. It uses a container, networks and volumes of
its own and removes them. It needs the internet: it fetches busybox to play the other
container, asks Anthropic about a made-up key and GitHub for a sign-in code that nobody
will use.

## With a folder to work in

While `AKASH_FOLDERS=1` is set, the start scripts take a folder: `./akash FOLDER`. That
folder has to be on the computer that runs Docker, so here it is one in the virtual
computer. These scripts are started like `prove.ps1`, also while AkashOS runs. They make an
ordinary account there, give it the source of the last commit, and start AkashOS from there
with a folder of its own:

- `folder.ps1` checks that everything in the folder still belongs to the person, that Git
  works for them outside AkashOS, and what is still there after a restart and a sudden end.
  It makes a mistake in a terminal, then deletes everything there, and goes back each time.
  It also opens another folder of the same name and a linked worktree, and ends without a
  folder.
- `workspace.ps1` tries to get out of the workspace. Afterwards AkashOS still works in that
  folder, which is full of odd things by then.
- `closing.ps1` checks that closing a terminal ends everything that was started in it, also
  when that is as much as is allowed or keeps multiplying, and that `./akash stop` works
  beside all that.

`worker.sh` starts the container of the tools with one protection missing at a time. It has
to refuse every time. This uses the one that a folder was started with:

```powershell
Get-Content -Raw crates\akashd\lab\worker.sh |
    ssh -F D:\akash-build\lab\ssh_config akash-lab "tr -d '\r' | sh -s akashos-tools"
```

## Opening it in another browser

A window gets in with a ticket, which works once, for a minute or two. `lab.ps1` gives
one to the window it opens. This prints one for any other browser:

```powershell
ssh -F D:\akash-build\lab\ssh_config akash-lab docker exec akashos /akashd window-ticket
```

Open `http://127.0.0.1:7803/#enter=` with the ticket after it. A script trades the ticket
for a proof and sends that with every request, as `Enter-Window` and `Send` in `checks.ps1`
do. After a restart of AkashOS, both need a new ticket.

## What runs where

| Part | Where it runs |
| --- | --- |
| Linux, Docker Engine, the build, `akashd` in its container | In the virtual computer, on 8 of this PC's 24 processor threads |
| That computer's disk and network | QEMU's devices; the disk is a file in `D:\akash-build\lab` |
| Docker's command line, the ssh tunnel, the browser | Directly on Windows |

To see which way it runs, look for `Hypervisor detected: Microsoft Hyper-V` in what
`ssh -F D:\akash-build\lab\ssh_config akash-lab dmesg` prints. Without that line every
instruction is translated.

Docker answers 10 to 13 s after power-on, and 500 small programs start in 0.2 s. Translated,
power-on alone took over a minute. A time also depends on what else this PC does, so write
down how busy it was. With other work keeping its processors 95 % busy, power-on took between
19 s and three minutes, until the virtual computer got a higher priority than that work. A
time measured from Windows includes the ssh tunnel as well.

## Setting it up again

Everything lives in `D:\akash-build`. No admin rights are needed.

1. Get [QEMU for Windows](https://qemu.weilnetz.de/w64/) (11.2.0 was used) and compare it
   with the `.sha512` file next to it. Unpack it, don't install it:
   `& 'C:\Program Files\7-Zip\7z.exe' x <file> -oD:\akash-build\qemu`
2. Get [Alpine's mini root filesystem](https://alpinelinux.org/downloads/) (3.25.1, x86_64).
   It becomes a WSL1 distro that only makes the disk, which takes half a minute:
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
