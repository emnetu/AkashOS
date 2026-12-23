# AkashOS in QEMU

The VM takes the x86-64 **product image** as input. It copies `/akashd` (including
the WebAssembly surface) and its CA bundle, never the source tree. There is no
second build of either Rust program and no Docker daemon inside the VM.

## Make a bundle

From the repository root, with Docker BuildKit:

```sh
docker build --platform linux/amd64 -t akashos:local .
docker build --platform linux/amd64 --output type=local,dest=../akash-machine vm
```

Skip the first command if you already have the image. For another tag or a
registry digest, pass `--build-arg AKASH_IMAGE=...` to the second one. Use the
same image ID for repeat builds. Keep the output outside your source tree.

The builder uses a pinned Debian base, signed snapshot indexes and the package
hashes in those indexes. It needs no privileged container, loop device or disk
mount. `SHA256SUMS` covers the kernel, initramfs, read-only SquashFS system and
empty 2 GiB ext4 disk in a sparse qcow2 file.

## Inside the machine

QEMU loads Linux and a small initramfs directly. Only the needed VirtIO,
filesystem, input and power drivers come along. BusyBox switches to the
read-only system, mounts a separate writable disk at `/state` and starts
`akashd` as UID 65532. Its data and keys live on that disk; the browser's home
is temporary. The service listens only on **guest** loopback, port 7804. The
guest has outbound user-mode networking and no port forwarded to the host.

After `/api/health` answers, Cage gives the whole display to Cog (WPE WebKit)
under a separate unprivileged account. No display manager, login, desktop or
browser toolbar runs. Software rendering works without a host GPU passthrough.
ACPI power-off closes Cog, sends the service SIGTERM, syncs and unmounts state.
