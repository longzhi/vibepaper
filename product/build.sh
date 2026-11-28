#!/usr/bin/env bash
# 出 VibePaper 的镜像：调 qingos 的工具（ADR 0047）。qingos 放在平级的目录，QINGOS= 能换。
#   product/build.sh                 # 32 位 ARM，给 QEMU 的 virt（现在只有这个）
# macOS 自带的 bash 太旧，qingos 的脚本要新的：brew install bash，PATH 里把 /opt/homebrew/bin 放前面。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
cd "$QINGOS"
ARCH=${ARCH:-armv7} MACHINE="$HERE/../machine" PRODUCT="$HERE" QING_OUT="$HERE/../out/${ARCH:-armv7}" image/docker/build.sh
