#!/usr/bin/env bash
# 出一个 VibePaper 的发布，给设备在线升级用（docs/ota.md）。
#   product/release.sh                 # 通道 stable，写到 out/releases/
#   VP_CHANNEL=beta product/release.sh
#   VP_DEBUG=1 product/release.sh      # 根文件系统用带 busybox 的那份（调板子时）
# 版本号在 product/qing.toml 的 [update] version：每发一次先改它。同一个版本不能发两次。
# 先出好：product/pack-kindle.sh（根文件系统）和板子的 boot.img（qingos 的 image/board/kindlepw1/build.sh）。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
O=$HERE/../out/kindlepw1
REL=${VP_RELEASES:-$HERE/../out/releases}
KEY=${VP_OTA_KEY:-$HOME/.config/qing/vibepaper-ota.key}
CH=${VP_CHANNEL:-stable}
[ -f "$KEY" ] || { echo "没有私钥 $KEY（qing ota keygen $KEY product/update-keys/vibepaper.pub）" >&2; exit 1; }
for f in boot.img rootfs.cpio.gz qing.toml; do [ -f "$O/$f" ] || { echo "没有 $O/$f：先出镜像" >&2; exit 1; }; done
# 设备装的是这个目录里的 boot.img、rootfs.cpio.gz；qing.toml 给出发布的工具读版本。
S=$(mktemp -d); trap 'rm -rf "$S"' EXIT
cp "$O/boot.img" "$S/boot.img"
cp "$O/$([ -n "${VP_DEBUG:-}" ] && echo rootfs-debug.cpio.gz || echo rootfs.cpio.gz)" "$S/rootfs.cpio.gz"
# 镜像里的那份配置（build.sh 加了 build 那一行）。
gzip -dc "$S/rootfs.cpio.gz" | (cd "$S" && cpio -id --quiet etc/qing.toml 2>/dev/null) && mv "$S/etc/qing.toml" "$S/qing.toml" && rmdir "$S/etc"
mkdir -p "$REL"
PREV="$REL/kindlepw1/$CH.json"
( cd "$QINGOS" && cargo run -q -p qdevice -- ota release "$S" "$REL" --channel "$CH" --key "$KEY" $([ -f "$PREV" ] && echo --prev "$PREV") )
echo "发布写在 $REL（通道 $CH）。设备的 [update] url 是 https://updates.korekore.ai/vibepaper：这份发布要传到那里设备才取得到（docs/ota.md，还没做）"
