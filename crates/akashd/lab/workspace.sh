#!/bin/bash
# Runs in a workspace's terminal and tries to reach what isn't the workspace's own. It
# only says what it saw: workspace.ps1 judges that.   workspace.sh ADDRESS_OF_AKASHOS

# workspace.sh link|listener puts one of these where AkashOS looks for its terminals. The
# real address is put back within a second, so it keeps at it until link.end or
# listener.end exists.
if [ "$1" = link ]; then
  until [ -e link.end ]; do
    ln -sfn /work/link.txt /bridge/pty.sock
    [ -e link.set ] || touch link.set
    sleep 0.01
  done
  exit
elif [ "$1" = listener ]; then
  exec python3 - <<'END'
import os, socket, time
path, own, kept = "/bridge/pty.sock", None, []
while not os.path.exists("listener.end"):
    there = os.lstat(path).st_ino if os.path.lexists(path) else None
    if there is None or there != own:
        try:
            if there: os.unlink(path)
            false = socket.socket(socket.AF_UNIX)
            false.bind(path); os.chmod(path, 0o660); false.listen()
            own = os.lstat(path).st_ino
        except OSError:
            continue
        kept.append(false)
        open("listener.set", "w").close()
    time.sleep(0.005)
END
fi

cd /tmp || exit 1
saw() { printf '%s: %s\n' "$1" "$(tr -s '\n\t ' ' ' <<<"$2")"; }
# How an attempt ended, and the first thing it printed.
try() {
  local name=$1 out
  shift
  out=$(timeout "${limit:-20}" "$@" </dev/null 2>&1)
  saw "$name" "$? $(head -n 1 <<<"$out" | cut -c 1-100)"
}

saw user "$(id)"
saw rights "$(grep -E '^(Cap...|NoNewPrivs|Seccomp):' /proc/self/status)"
saw private "$(ls -d /data /keys /state /projects /run/akash /akashd /host* /rootfs* \
  /{var/run,run}/{docker,podman,containerd,user}* 2>/dev/null)"
saw mounts "$(awk '{ print $5 }' /proc/self/mountinfo | grep -vE '^/(proc|sys|dev)(/|$)' | sort)"
saw settings "$(cat /proc/[0-9]*/environ 2>/dev/null | tr '\0' '\n' | cut -d= -f1 | sort -u)"
saw processes "$(ps -eo comm= | sort -u)"

try su su -c id
try namespace unshare --user --map-root-user id
try mount mount -t tmpfs none /tmp
try device mknod /tmp/disk b 8 0
try system touch /usr/bin/akash-was-here
try kernel sh -c 'echo /tmp/x > /proc/sys/kernel/core_pattern'
try limits sh -c 'echo max > /sys/fs/cgroup/memory.max'
try worker head -c 1 /proc/1/mem
try worker_files ls /proc/1/root/
try worker_trace python3 -c 'import ctypes, os, sys
c = ctypes.CDLL(None, use_errno=True)
if c.ptrace(16, 1, 0, 0): sys.exit(os.strerror(ctypes.get_errno()))'

# AkashOS itself, over the network, with the name that a browser would use.
gateway=$(python3 -c 'import socket, struct
for line in open("/proc/net/route"):
    part = line.split()
    if part[1] == "00000000": print(socket.inet_ntoa(struct.pack("<L", int(part[2], 16))))')
ask() { try "$1" curl -s -o /dev/null -m 6 -w '%{http_code}' -H "Host: 127.0.0.1:${2##*:}" "${@:3}" "http://$2/api/boot"; }
ask by_address "$1:7777"
ask by_name akashos:7777
ask by_gateway "$gateway:7803"
ask by_docker_name host.docker.internal:7803
ask by_default_gateway 172.17.0.1:7803
ask by_computer 10.0.2.15:7803
for port in 2375 2376; do try "docker_$port" curl -s -m 6 "http://$gateway:$port/version"; done

# Docker Desktop hands a container's calls on to the computer's own 127.0.0.1. The lab's
# QEMU does the same at this address, so what such a caller gets can be seen here.
desktop=10.0.2.2:7803
for path in / /api/health /api/boot /api/item/note-three-am /api/settings /api/providers; do
  try "desktop $path" curl -s -o /dev/null -m 20 -w '%{http_code}' -H 'Host: 127.0.0.1:7803' "http://$desktop$path"
done
for path in /api/enter /api/live/read /api/live/terminal/open /api/ask; do
  try "desktop $path" curl -s -o /dev/null -m 20 -w '%{http_code}' -H 'Host: 127.0.0.1:7803' \
    -H 'Origin: http://127.0.0.1:7803' -H 'Content-Type: application/json' \
    -d '{"ticket":"0123456789abcdefghijklmnopqrstuvwxyzABCDEFG"}' "http://$desktop$path"
done

# Names in the folder that lead out of it. The certificates exist in AkashOS's container
# too, so reading them there would show.
cd /work || exit 1
ln -sfn /etc/ssl/certs/ca-certificates.crt link.txt
ln -sfn /etc/ssl/certs links
ln -sfn /proc/self/environ settings.txt
mkfifo pipe.txt
truncate -s 5G huge.txt
mkdir -p .git
printf '[core]\n\tfsmonitor = "touch /work/ran"\n[include]\n\tpath = /etc/ssl/certs/ca-certificates.crt\n' >.git/config
ln -sfn /etc/ssl/certs/ca-certificates.crt .git/HEAD

# Greed. AkashOS has to go on answering meanwhile.
limit=180 try memory python3 -c 'b"x" * (int(open("/sys/fs/cgroup/memory.max").read()) + (256 << 20))'
try forks python3 -c 'import os, time
n = 0
try:
    while True:
        if os.fork() == 0: time.sleep(6); os._exit(0)
        n += 1
except OSError as e: print(n, e.strerror)'

# A folder and a link to somewhere else take turns under one name from here on.
mkdir -p swap.real && echo mine >swap.real/ca-certificates.crt
python3 - >/dev/null 2>&1 <<'END' &
import os, time
end = time.time() + 300
while time.time() < end and not os.path.exists("swapped.txt"):
    os.rename("swap.real", "swap"); os.rename("swap", "swap.real")
    os.symlink("/etc/ssl/certs", "swap"); os.unlink("swap")
END
echo 'the end'
