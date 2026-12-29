#!/bin/bash
# 板子 kindlepw1（Kindle Paperwhite 第一代）：出一个 kexec 用的文件 boot.img。
# boot.img = zImage（里面带第一段引导）+ 设备树。它不带 QingOS 的根文件系统。
# 在 Linux 容器里跑。要 gcc-arm-linux-gnueabihf、gcc-arm-linux-gnueabi、device-tree-compiler、一个静态的 armhf busybox。
#
#   kernel/build.sh <输出目录>
#
# 环境变量：
#   KERNEL_SRC=<目录>   内核源码（默认 <输出目录>/linux，没有就浅克隆主线 $LINUX_TAG）
#   EPDC_FW=<文件>      这台设备的波形文件（出厂系统的 /var/local/eink/panel/*.wrf）。每台不一样，不进仓库。
#   WIFI_FW=<目录>      AR6003 的固件目录，里面是 ath6k/AR6003/hw2.1.1/。从出厂系统取，不进仓库。
#   BUSYBOX=<文件>      静态的 armhf busybox
#   GENERIC=1           出通用的：不要 EPDC_FW、WIFI_FW。这两样由设备上的 kexec/getfw.sh 取，经 initrd 交进来。
#                       设备树写上 initrd 的地方，去掉 qing.dev=1。网页刷机用这一份（web/README.md）。
#   BOOTARGS_EXTRA=     接在内核命令行后面，比如 "qing.dev=1 qing.usbhost=<地址>"
set -euo pipefail
LINUX_TAG=v7.3   # 补丁是对着这个版本做的
OUT=$(realpath -m "${1:?输出目录}")
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=${KERNEL_SRC:-$OUT/linux}
GENERIC=${GENERIC:-}
[ -n "$GENERIC" ] || : "${EPDC_FW:?要这台设备的波形文件}" "${WIFI_FW:?要 AR6003 的固件目录}"
: "${BUSYBOX:?要静态的 armhf busybox}"
mkdir -p "$OUT"
if [ ! -f "$SRC/Makefile" ]; then
  echo "   拉源码：主线 $LINUX_TAG（电子纸驱动在 patches/0001 里）"
  git clone -q --depth 1 --branch "$LINUX_TAG" https://github.com/torvalds/linux "$SRC"
fi
cd "$SRC"
for p in "$HERE"/patches/*.patch; do
  git apply --check "$p" 2>/dev/null && git apply "$p" && echo "   补丁 $(basename "$p")"
done
cp "$HERE/imx50-amazon-celeste.dts" arch/arm/boot/dts/nxp/imx/
if [ -n "$GENERIC" ]; then
  # 地址是 kload.c 的 INITRD_ADDR，大小是 getfw.sh 的 SIZE（2 MB）。三处一起改。
  sed -i -e 's|qing\.dev=1 ||' -e 's|^\(\t*\)bootargs = .*|&\n\1linux,initrd-start = <0x74000000>;\n\1linux,initrd-end = <0x74200000>;|' arch/arm/boot/dts/nxp/imx/imx50-amazon-celeste.dts
fi
if [ -n "${BOOTARGS_EXTRA:-}" ]; then
  sed -i "s|\(bootargs = \"[^\"]*\)\";|\1 $BOOTARGS_EXTRA\";|" arch/arm/boot/dts/nxp/imx/imx50-amazon-celeste.dts
fi
grep -q imx50-amazon-celeste arch/arm/boot/dts/nxp/imx/Makefile || sed -i 's/imx50-evk.dtb/imx50-amazon-celeste.dtb imx50-evk.dtb/' arch/arm/boot/dts/nxp/imx/Makefile

# 第一段引导：busybox、Wi‑Fi 的固件、stage1/init。电子纸的波形文件编进内核（驱动在根文件系统以前就要它）。
R=$OUT/stage1
rm -rf "$R" && mkdir -p "$R"/{bin,proc,sys,dev,us,newroot,lib/firmware} "$OUT/fw/imx/epdc"
install -m 0755 "$BUSYBOX" "$R/bin/busybox"
for a in sh losetup mount umount zcat cpio switch_root sleep reboot mkdir cp echo cat ls; do ln -s busybox "$R/bin/$a"; done
[ -n "$GENERIC" ] || cp -r "$WIFI_FW/ath6k" "$R/lib/firmware/"
install -m 0755 "$HERE/stage1/init" "$R/init"
[ -n "$GENERIC" ] || cp "$EPDC_FW" "$OUT/fw/imx/epdc/epdc.fw"

export ARCH=arm CROSS_COMPILE=${CROSS_COMPILE:-arm-linux-gnueabihf-}
B=$OUT/build
make -s O="$B" imx_v6_v7_defconfig
scripts/kconfig/merge_config.sh -m -O "$B" "$B/.config" "$HERE/kernel.config" >/dev/null
scripts/config --file "$B/.config" --set-str INITRAMFS_SOURCE "$R" --enable INITRAMFS_COMPRESSION_GZIP \
  --set-str EXTRA_FIRMWARE "$([ -n "$GENERIC" ] || echo imx/epdc/epdc.fw)" --set-str EXTRA_FIRMWARE_DIR "$OUT/fw"
make -s O="$B" olddefconfig
make -s O="$B" -j"${JOBS:-$(nproc)}" zImage nxp/imx/imx50-amazon-celeste.dtb
cat "$B/arch/arm/boot/zImage" "$B/arch/arm/boot/dts/nxp/imx/imx50-amazon-celeste.dtb" > "$OUT/boot.img"
ls -l "$OUT/boot.img"
