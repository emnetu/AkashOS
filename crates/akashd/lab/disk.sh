#!/bin/sh
# Makes the virtual Linux computer: Alpine with Docker Engine, and a way in over ssh.
# Writes its kernel and disk to the folder it is given. README.md says how to run it.
set -eu
out=${1:?name the folder that has id_ed25519.pub in it}
root=/opt/akash-lab
alpine=https://dl-cdn.alpinelinux.org/alpine/v3.25

apk add -q e2fsprogs openssh-keygen qemu-img

rm -rf "$root"
mkdir -p "$root/etc/apk" "$root/root/.ssh"
cp -R /etc/apk/keys "$root/etc/apk/"
cp /etc/resolv.conf "$root/etc/"
printf '%s\n' "$alpine/main" "$alpine/community" >"$root/etc/apk/repositories"
apk --root "$root" --initdb --arch x86_64 add -q \
  alpine-base docker docker-cli-buildx e2fsprogs-extra linux-virt openssh-server

echo akash-lab >"$root/etc/hostname"
echo '/dev/vda / ext4 rw,noatime 0 1' >"$root/etc/fstab"
printf '%s\n' 'auto lo' 'iface lo inet loopback' 'auto eth0' 'iface eth0 inet dhcp' \
  >"$root/etc/network/interfaces"

# Only this key gets in, and only through the port that QEMU opens on 127.0.0.1. Every
# connection comes from there, so ssh doesn't count how many one address opens.
ssh-keygen -A -f "$root" >/dev/null
install -m 600 "$out/id_ed25519.pub" "$root/root/.ssh/authorized_keys"
chmod 700 "$root/root/.ssh"
cat >"$root/etc/ssh/sshd_config.d/akash.conf" <<'END'
PermitRootLogin prohibit-password
PasswordAuthentication no
AllowTcpForwarding yes
PerSourcePenalties no
END

# The disk is made small and grows to its full size at the first start. Part of it stands
# in for memory when two large crates compile at once.
cat >"$root/etc/local.d/disk.start" <<'END'
#!/bin/sh
resize2fs /dev/vda
[ -f /swap ] || { fallocate -l 4G /swap && chmod 600 /swap && mkswap /swap; }
swapon /swap
END
# Otherwise the disk stays busy and the computer cannot shut down cleanly.
printf '%s\n' '#!/bin/sh' 'swapoff /swap' >"$root/etc/local.d/disk.stop"
chmod +x "$root/etc/local.d/disk.start" "$root/etc/local.d/disk.stop"

start() {
  level=$1
  shift
  for service in "$@"; do chroot "$root" rc-update -q add "$service" "$level"; done
}
start sysinit devfs dmesg mdev hwdrivers
start boot modules sysctl hostname bootmisc hwclock local
start default networking cgroups sshd docker
start shutdown mount-ro killprocs savecache

cp "$root/boot/vmlinuz-virt" "$out/vmlinuz"
cp "$root/boot/initramfs-virt" "$out/initrd"
rm -f /opt/akash-lab.raw
mke2fs -q -t ext4 -d "$root" /opt/akash-lab.raw 1536M
qemu-img convert -O qcow2 /opt/akash-lab.raw "$out/lab.qcow2"
qemu-img resize -q "$out/lab.qcow2" 60G
# A new disk is a new computer to ssh.
rm -rf "$root" /opt/akash-lab.raw "$out/known_hosts"
ls -l "$out"
