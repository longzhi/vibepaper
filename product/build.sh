#!/usr/bin/env bash
# 出 VibePaper 的镜像：调 qingos 的工具（ADR 0047）。qingos 放在平级的目录，QINGOS= 能换。
#   product/build.sh                 # 机型 qemu：32 位 ARM，给 QEMU 的 virt
#   VP_MACHINE=kindlepw1 product/build.sh   # 机型 kindlepw1：真设备的配置，产物在 out/kindlepw1/
#   VP_PUBLIC=1 VP_MACHINE=kindlepw1 product/build.sh   # 给别人用的：控制台默认关、口令随机，不带开发时的名字和地点（web/README.md）
# macOS 自带的 bash 太旧，qingos 的脚本要新的：brew install bash，PATH 里把 /opt/homebrew/bin 放前面。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
MACHINE_DIR=$HERE/../machine/${VP_MACHINE:-qemu}
[ -z "${VP_PUBLIC:-}" ] || MACHINE_DIR=$(python3 "$HERE/public-machine.py" "$MACHINE_DIR" "$HERE/../out/public/${VP_MACHINE:-qemu}")
cd "$QINGOS"
ARCH=${ARCH:-armv7} MACHINE="$MACHINE_DIR" PRODUCT="$HERE" QING_OUT="$HERE/../out/$([ "${VP_MACHINE:-qemu}" = qemu ] && echo "${ARCH:-armv7}" || echo "$VP_MACHINE")" image/docker/build.sh
