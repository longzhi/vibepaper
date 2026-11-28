#!/usr/bin/env bash
# 出 VibePaper 的镜像：调 qingos 的工具（ADR 0047）。qingos 放在平级的目录，QINGOS= 能换。
#   product/build.sh                 # 32 位 ARM，给 QEMU 的 virt（现在只有这个）
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
cd "$QINGOS"
ARCH=${ARCH:-armv7} PRODUCT="$HERE" QING_OUT="$HERE/../out/${ARCH:-armv7}" image/docker/build.sh
