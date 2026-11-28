#!/bin/sh
# 从 Mac 上把 VibePaper 起到 Kindle 上。Kindle 要在出厂系统里、USBNetwork 开着、插着 USB 线（docs/jailbreak.md）。
# 不写出厂的分区：文件放在用户盘的 vp/ 目录，内核经 kexec 起来（docs/boot.md）。重启 Kindle 就回到出厂系统。
#   product/kindle-boot.sh            # 起
#   product/kindle-boot.sh --files    # 先把 out/kindlepw1 里的内核、根文件系统放进槽 a，再从 a 起
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
O=$HERE/../out/kindlepw1
K=169.254.15.244          # 出厂系统在 USB 线上的地址（usbnet/etc/config 的 KINDLE_IP）
IF=$(ifconfig -l | tr ' ' '\n' | while read i; do ifconfig "$i" 2>/dev/null | grep -q "inet 169.254" && echo "$i"; done | head -1)
[ -n "$IF" ] || { echo "Mac 上没有 169.254 的网口：Kindle 不在出厂系统里，或者线没插"; exit 1; }
A=$(mktemp); printf '#!/bin/sh\necho\n' > "$A"; chmod +x "$A"   # USB 线上的 dropbear 不查口令，给空的
kssh() { SSH_ASKPASS=$A SSH_ASKPASS_REQUIRE=force ssh -o ConnectTimeout=8 -o UserKnownHostsFile=/dev/null -o StrictHostKeyChecking=no -o LogLevel=ERROR -o HostKeyAlgorithms=+ssh-rsa -o PreferredAuthentications=password -o PubkeyAuthentication=no -B "$IF" root@$K "$@"; }
put() { [ "${FORCE:-}" = 1 ] || ! kssh -n "[ -f /mnt/us/vp/$2 ]" 2>/dev/null || return 0; echo "   传 $2"; kssh "cat > /mnt/us/vp/$2" < "$1"; }
[ "${1:-}" = --files ] && FILES=1
kssh -n 'mkdir -p /mnt/us/vp/a /mnt/us/vp/b; lipc-set-prop com.lab126.powerd preventScreenSaver 1'
# 引导用的三个小文件每次都传：选槽的脚本、kload、kexec 模块。
FORCE=1 put "$O/boot.sh" boot.sh
FORCE=1 put "$O/kload" kload
FORCE= put "$O/kexec-mod.ko" kexec-mod.ko
# 系统在两个槽里（docs/ota.md）。第一次、或者带 --files：把 out/kindlepw1 的这一版放进槽 a，下次从 a 起。
# 平时不带 --files：槽里是什么就起什么（在线升级写的那一版也在槽里）。
FORCE=${FILES:-} put "$O/boot.img" a/boot.img
FORCE=${FILES:-} put "$O/rootfs-debug.cpio.gz" a/rootfs.cpio.gz
if [ -n "${FILES:-}" ] || ! kssh -n '[ -f /mnt/us/vp/boot.env ]' 2>/dev/null; then
  kssh -n 'printf "BOOT_ORDER=\"a b\"\nBOOT_a_LEFT=\"3\"\nBOOT_b_LEFT=\"3\"\n" > /mnt/us/vp/boot.env; sync'
fi
FORCE= put "$O/state-empty.img" state.img      # 状态盘只在没有时放一份空的，不盖掉里面的登录和设置
echo "   选槽，跳进主线内核"
( kssh -n 'sync; sh /mnt/us/vp/boot.sh' 2>&1 | grep "qing:" & ) ; sleep 8; pkill -f "vp/boot.sh" 2>/dev/null || true
n=0; until ping -c1 -t1 192.168.7.1 >/dev/null 2>&1; do n=$((n+1)); [ $n -gt 60 ] && { echo "两分钟没等到 QingOS。看门狗会让 Kindle 回到出厂系统，日志在它的 /var/log/messages（以 # 开头的行）"; exit 1; }; sleep 2; done
echo "VibePaper 起来了：http://192.168.7.1/  口令在机型配置里"
rm -f "$A"
