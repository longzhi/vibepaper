#!/bin/bash
# 在开发机上验 getfw.sh：假的出厂系统，用 busybox 的 sh 跑。要 busybox、cpio。
#   kernel/kexec/getfw-test.sh
set -euo pipefail
G=$(cd "$(dirname "$0")" && pwd)/getfw.sh
T=$(mktemp -d); R=$T/root; D=$T/vp
W=$R/opt/ar6k/target/AR6003/hw2.1.1/bin; P=$R/var/local/eink/panel
mkdir -p "$D" "$W" "$P" "$R/proc/sys/kernel"
echo 'Hardware : Amazon.com MX50 YOSHIME Board' > "$R/proc/cpuinfo"
echo 2.6.31-rt11-lab126 > "$R/proc/sys/kernel/osrelease"
rnd() { head -c "$1" /dev/urandom > "$2"; }
rnd 1539711 "$P/x.wrf"; rnd 53796 "$W/athwlan.bin"; rnd 3537 "$W/otp.bin.yoshime"; rnd 140 "$W/data.patch.hw3_0.bin"
rnd 2048 "$W/AR6803_v13_WiFiOnly_x.bin"; rnd 2048 "$W/AR6803_v13_3G_x.bin"
run() { QING_ROOT=$R QING_TMP=$T busybox sh "$G" "$D" 2>&1; }
bad() { echo "没过：$1" >&2; exit 1; }
refuse() { local out; if out=$(run); then bad "$1：该停下，没停"; fi; [[ $out == *"$2"* ]] || bad "$1：$out"; [ ! -e "$D/fw.cpio" ] || bad "$1：留下了 fw.cpio"; echo "过：$1"; }

sed -i 's/YOSHIME/WARIO/' "$R/proc/cpuinfo"; refuse "别的型号" FW-MODEL; sed -i 's/WARIO/YOSHIME/' "$R/proc/cpuinfo"
echo 3.0.35-lab126 > "$R/proc/sys/kernel/osrelease"; refuse "别的内核" FW-KERNEL; echo 2.6.31-rt11-lab126 > "$R/proc/sys/kernel/osrelease"
cp "$P/x.wrf" "$P/y.wrf"; refuse "两个波形文件" FW-WAVEFORM; rm "$P/y.wrf"
mv "$P/x.wrf" "$T/x.wrf"; refuse "没有波形文件" FW-WAVEFORM
head -c 3000000 /dev/zero > "$P/x.wrf"; refuse "太大" FW-SIZE; mv "$T/x.wrf" "$P/x.wrf"
mv "$W/athwlan.bin" "$T/"; refuse "缺 Wi‑Fi 固件" FW-WIFI; mv "$T/athwlan.bin" "$W/"

run
[ "$(wc -c < "$D/fw.cpio")" -eq 2097152 ] || bad "大小"
mkdir "$T/u"; (cd "$T/u" && cpio -idm --quiet < "$D/fw.cpio")
A=$T/u/lib/firmware/ath6k/AR6003/hw2.1.1
cmp "$T/u/lib/firmware/imx/epdc/epdc.fw" "$P/x.wrf"; cmp "$A/athwlan.bin" "$W/athwlan.bin"; cmp "$A/otp.bin" "$W/otp.bin.yoshime"
cmp "$A/data.patch.bin" "$W/data.patch.hw3_0.bin"; cmp "$A/bdata.bin" "$W/AR6803_v13_WiFiOnly_x.bin"
echo "过：打包，五个文件都一样"
B=$(stat -c %i "$D/fw.cpio"); run; [ "$B" = "$(stat -c %i "$D/fw.cpio")" ] || bad "已经有了还重做"; echo "过：已经有了就不动"
