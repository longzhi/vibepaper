#!/bin/sh
# 板子 kindlepw1：从出厂系统里取这台设备自己的波形文件和 Wi‑Fi 固件，打成 vp/fw.cpio。在出厂系统里跑（busybox 的 sh）。
# 通用的 boot.img（GENERIC=1 kernel/build.sh）里没有这两样。boot.sh 把 fw.cpio 当 initrd 一起交给新内核。
# boot.sh 每次起以前跑它。已经有 fw.cpio 就什么都不做。
# 只读出厂系统，只写用户盘的 vp/fw.cpio。不是 Paperwhite 第一代、固件不对，就停下，boot.sh 不跳。
#
#   getfw.sh [目录]        目录默认 /mnt/us/vp
#   QING_ROOT=<目录>       出厂系统的根在哪（测试用）
D=${1:-/mnt/us/vp}
R=$QING_ROOT
OUT=$D/fw.cpio
SIZE=2097152   # 和设备树里 linux,initrd-end 减 linux,initrd-start 一样
T=${QING_TMP:-/tmp}/qing-fw.$$
no() { echo "qing: $1" >&2; rm -f "$T"; exit 1; }
size() { wc -c < "$1" | tr -d ' '; }

grep -q YOSHIME "$R/proc/cpuinfo" 2>/dev/null || no "FW-MODEL 不是 Kindle Paperwhite 第一代，不跳"
[ "$(cat "$R/proc/sys/kernel/osrelease" 2>/dev/null)" = 2.6.31-rt11-lab126 ] || no "FW-KERNEL 出厂内核不是 2.6.31-rt11-lab126，不跳"
[ -f "$OUT" ] && [ "$(size "$OUT")" = $SIZE ] && exit 0

set -- "$R"/var/local/eink/panel/*.wrf
[ $# = 1 ] && [ -f "$1" ] || no "FW-WAVEFORM 波形文件该有一个，找到 $# 个：$*"
WRF=$1
W=$R/opt/ar6k/target/AR6003/hw2.1.1/bin
set -- "$W"/AR6803_*WiFiOnly*.bin
[ $# = 1 ] && [ -f "$1" ] || no "FW-WIFI Wi‑Fi 的校准数据该有一个，找到 $# 个：$*"
CAL=$1
for f in athwlan.bin otp.bin.yoshime data.patch.hw3_0.bin; do [ -s "$W/$f" ] || no "FW-WIFI 没有 $W/$f"; done

# cpio 的 newc 格式：110 字节的头、名字、内容，后两样各补零到 4 的倍数。出厂系统里不一定有 cpio，所以自己写。
INO=0
zero() { [ "$1" = 0 ] || dd if=/dev/zero bs=1 count="$1" 2>/dev/null; }
head() {  # 模式 大小 名字
  INO=$((INO+1))
  L=$((${#3}+1))
  printf '070701%08X%08X%08X%08X%08X%08X%08X%08X%08X%08X%08X%08X%08X%s\0' $INO "$1" 0 0 1 0 "$2" 0 0 0 0 $L 0 "$3"
  zero $(( (4 - (110 + L) % 4) % 4 ))
}
dir() { head 16877 0 "$1"; }
file() {  # 源 名字
  N=$(size "$1")
  head 33188 "$N" "$2"
  cat "$1" || return 1
  zero $(( (4 - N % 4) % 4 ))
}
A=lib/firmware/ath6k/AR6003/hw2.1.1
{
  dir lib && dir lib/firmware && dir lib/firmware/imx && dir lib/firmware/imx/epdc &&
  file "$WRF" lib/firmware/imx/epdc/epdc.fw &&
  dir lib/firmware/ath6k && dir lib/firmware/ath6k/AR6003 && dir $A &&
  file "$W/athwlan.bin" $A/athwlan.bin &&
  file "$W/otp.bin.yoshime" $A/otp.bin &&
  file "$W/data.patch.hw3_0.bin" $A/data.patch.bin &&
  file "$CAL" $A/bdata.bin &&
  head 0 0 'TRAILER!!!'
} > "$T" || no "FW-WRITE 打包没成"
N=$(size "$T")
[ "$N" -le $SIZE ] || no "FW-SIZE 波形和固件一共 $N 字节，超过 $SIZE"
# 后面补零到固定的大小：设备树里写死了 initrd 到哪里结束。
{ cat "$T"; dd if=/dev/zero bs=1024 count=$(( (SIZE - N) / 1024 )) 2>/dev/null; zero $(( (SIZE - N) % 1024 )); } > "$OUT.new" &&
  [ "$(size "$OUT.new")" = $SIZE ] && sync && mv "$OUT.new" "$OUT" && sync || { rm -f "$OUT.new"; no "FW-WRITE 写不了 $OUT"; }
rm -f "$T"
echo "qing: 取好了波形文件和 Wi‑Fi 固件（$N 字节）"
