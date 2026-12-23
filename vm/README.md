# AkashOS in QEMU

The VM takes the x86-64 **product image** as input. It copies `/akashd` (including
the WebAssembly surface), the CA bundle and the complete GitHub Copilot CLI,
never the source tree. The root Dockerfile alone selects and verifies the CLI
release. There is no second build of either Rust program and no Docker daemon
inside the VM.

## Make a bundle

From the repository root, with Docker BuildKit:

```sh
docker build --platform linux/amd64 --provenance=false -t akashos .
docker build --platform linux/amd64 --output type=local,dest=../akash-machine vm
```

Skip the first command if `akash` or `akash.cmd` already built `akashos` for
Linux/amd64. To use another tag or digest, add `--build-arg AKASH_IMAGE=...`
to the second command. Use the same image ID for repeat builds. Keep the
output outside your source tree.

The builder uses a pinned Debian base and signed snapshot indexes. It takes
Cog 0.18.5 from the same snapshot, pinned by SHA-256, for its Wayland mouse
click fix. The other packages come from trixie. No privileged container, loop
device or disk mount is needed. `SHA256SUMS` covers the kernel, initramfs,
read-only SquashFS system and empty 2 GiB ext4 disk in a sparse qcow2 file.
Allow about **565 MiB** for the bundle before first boot (542 MiB for the
compressed system in a local x86-64 build). The writable disk grows with use.

## Start and stop

Use a writable bundle folder, with `qemu-system-x86_64` on `PATH`. The host
needs a graphical build of QEMU with user networking, not Docker or Rust.
In an interactive terminal in that folder, run **`.\start.ps1`** on Windows
or **`./start`** on Linux/macOS. Don't redirect standard input: the terminal
is the power button. For unpacked QEMU, pass `-Qemu 'D:\path\qemu-system-x86_64.exe'`
on Windows or set `QEMU` to the executable on Unix.

The guest clock uses the host's time zone, including daylight saving changes.
To choose a different zone, set `TZ` to an IANA name such as `Europe/Paris`
before starting. The hardware clock stays in UTC.

Use **`.\start.ps1 -Project`** or **`./start --project`** to let AkashOS work
in **Notebook** on the guest disk. This creates `/state/Notebook` once and
grants only that folder, only for this boot. No host folder, shell or terminal
worker is shared. Start with the same option to reopen the folder.
When the surface is ready, type **`next`** in the launch terminal and press
Enter to go to `#next` in the same AkashOS window. A new Notebook starts
with a small Rust project and its own local Git history. Open Notebook, ask
`file label`, open `src/labels.rs`, then ask `What did I change?` to see
how it now handles a single page. Git runs only in the builder. Starting
again never replaces your project with the example.

The guest uses four virtual CPUs, 3 GiB of RAM and a 1280 x 800 display.
Both launchers refuse to start while another `qemu-system-x86_64` is running.
On Windows (including Git Bash and WSL), they also require at least 6 GiB
free on C: because the page file can grow there even if the bundle is on
another drive.

The launchers prefer WHPX, KVM or Intel HVF when available and allow QEMU to
fall back to TCG with a 512 MiB translation cache. Software emulation can
take a while. QEMU may report an inactive display until the Linux graphics
driver loads. The serial log is `boot.log`.
If the swarm moves slowly, enter the studio, open the settings at the bottom
left and choose **Motion > Calm** to stop continuous animation.

To shut down AkashOS safely, switch back to the terminal and **press Enter**.
Wait for the command to return. If the VM has captured the keyboard, use
Ctrl+Alt+F in SDL to leave fullscreen. Don't force the window closed or press
Ctrl+C: that's a power cut.

On the first start, `empty.qcow2` is copied to **`state.qcow2`**. Later boots
use that same file. Back it up only while powered off and keep it private:
it holds both the data and the sealing key. To upgrade, copy it to the new
bundle before starting. Never share a live disk between two machines.

## Inside the machine

QEMU loads Linux and a small initramfs directly. Only the needed VirtIO,
filesystem, input and power drivers come along. BusyBox switches to the
read-only system, mounts a separate writable disk at `/state` and starts
`akashd` as UID 65532. Its data and keys live on that disk; the browser's home
is temporary. For provider sign-in, `AKASH_SCRATCH` points to `/run/akash`,
a private 64 MiB tmpfs owned by the service (0700, nosuid, nodev, noexec).
`COPILOT_CLI_DIST_DIR` points to the already unpacked `/usr/lib/copilot` on
the read-only system, so the CLI need not unpack itself into that small home.
The packer checks the executable and its headless native modules against the
guest's libraries. Only the sealed sign-in profile persists between boots,
not the temporary CLI home.

The service listens only on **guest** loopback, port 7804. The guest has
outbound user-mode networking and no port forwarded to the host.

After `/api/health` answers, Cage gives the whole display to Cog (WPE WebKit)
under a separate unprivileged account. Cog opens a private page in `/run/kiosk`
that redirects it to the service. The single-use ticket stays out of the
command line and is redacted from the boot log. No display manager, login,
desktop or browser toolbar runs. Software rendering works without a host GPU
passthrough.
The first serial port carries the boot log. The second accepts only `next`
and an empty line, never shell commands. Both Enter and ACPI power-off close Cog,
send the service SIGTERM, sync and unmount state.
