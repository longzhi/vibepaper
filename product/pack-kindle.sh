#!/usr/bin/env bash
# 出真机（Kindle Paperwhite 第一代）用的根文件系统：out/kindlepw1/rootfs.cpio.gz。
# 它当 initramfs 接在板子的内核后面，kexec 时一起装进内存（docs/boot.md）。不带内核。
# 字体直接放在根文件系统的 /usr/share/qing/fonts 里：设备上还没有给数据盘的分区。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
export PATH=/opt/homebrew/bin:$PATH
VP_MACHINE=kindlepw1 QINGOS=$QINGOS "$HERE/build.sh"
O=$(cd "$HERE/../out/kindlepw1" && pwd)
# 调试用的那份：VP_BUSYBOX=<静态的 armhf busybox> 时再出 rootfs-debug.cpio.gz，里面多一个 /debug/busybox。
# 内核命令行加 qing.exec=/debug/busybox,telnetd,-l,/debug/sh 就有 telnet（23 口，不要口令）。只在调板子时用。
BB=${VP_BUSYBOX:-}
[ -z "$BB" ] || cp "$BB" "$O/busybox.tmp"
TAG=qing-build:$(cat "$QINGOS/image/docker/Dockerfile" "$QINGOS/image/docker/musl-cc.sh" | shasum | cut -c1-12)
docker run --rm -v "$O:$O" -w "$O" "$TAG" bash -c '
  set -e
  rm -rf /tmp/r && cp -a rootfs /tmp/r
  mkdir -p /tmp/r/usr/share/qing/fonts && cp pick/fonts/* /tmp/r/usr/share/qing/fonts/
  chown -R 0:0 /tmp/r
  (cd /tmp/r && find . -print0 | cpio --null -o -H newc --quiet) | gzip -9 > rootfs.cpio.gz
  if [ -f busybox.tmp ]; then
    mkdir -p /tmp/r/debug && install -m 0755 busybox.tmp /tmp/r/debug/busybox && ln -sf busybox /tmp/r/debug/sh && rm busybox.tmp
    (cd /tmp/r && find . -print0 | cpio --null -o -H newc --quiet) | gzip -9 > rootfs-debug.cpio.gz
  fi
  ls -l rootfs*.cpio.gz | awk "{print \"   \" \$5 \"\t\" \$9}"'
