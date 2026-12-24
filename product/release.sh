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
# 发布只用固定的 QingOS 版本（qingos 的 ADR 0089）：检出的提交是 product/qingos.toml 的 rev，远端的标签也指着它，
# 根文件系统的构建记录里也是它。boot.img 里没有构建记录，这里查不到。调板子时（VP_DEBUG=1）不拦，只提醒。
wrong() {
  if [ -n "${VP_DEBUG:-}" ]; then echo "   注意：${1}。这份不能发布"; return; fi
  echo "$1" >&2; exit 1
}
read -r QV QREV < <(python3 -c 'import tomllib,sys; c=tomllib.load(open(sys.argv[1],"rb")); print(c["version"], c["rev"])' "$HERE/qingos.toml") \
  || { echo "product/qingos.toml 要写 version 和 rev" >&2; exit 1; }
HEAD=$(git -C "$QINGOS" rev-parse HEAD)
[ "$HEAD" = "$QREV" ] || wrong "$QINGOS 停在 ${HEAD}，product/qingos.toml 要 QingOS ${QV}（${QREV}）"
# 带说明的标签：^{} 那一行才是它指着的提交。
TAG=$(git -C "$QINGOS" ls-remote --tags origin "refs/tags/v$QV^{}") || { echo "连不上 qingos 的远端，查不了标签" >&2; exit 1; }
TAG=${TAG%%[[:space:]]*}
[ "$TAG" = "$QREV" ] || wrong "远端的标签 v$QV 指着 ${TAG:-（没有这个标签）}，product/qingos.toml 写的是 $QREV"
[ -f "$KEY" ] || { echo "没有私钥 ${KEY}（qing ota keygen $KEY product/update-keys/vibepaper.pub）" >&2; exit 1; }
for f in boot.img rootfs.cpio.gz qing.toml; do [ -f "$O/$f" ] || { echo "没有 $O/${f}：先出镜像" >&2; exit 1; }; done
# 设备装的是这个目录里的 boot.img、rootfs.cpio.gz；qing.toml 给出发布的工具读版本。
S=$(mktemp -d); trap 'rm -rf "$S"' EXIT
cp "$O/boot.img" "$S/boot.img"
cp "$O/$([ -n "${VP_DEBUG:-}" ] && echo rootfs-debug.cpio.gz || echo rootfs.cpio.gz)" "$S/rootfs.cpio.gz"
# 镜像里的那份配置（build.sh 加了 build 那一行）。
gzip -dc "$S/rootfs.cpio.gz" | (cd "$S" && cpio -id --quiet etc/qing.toml 2>/dev/null) && mv "$S/etc/qing.toml" "$S/qing.toml" && rmdir "$S/etc"
# 根文件系统是先出好的：构建记录要正好是这两个提交，没有 -dirty。
WANT="qingos $(git -C "$QINGOS" rev-parse --short HEAD) · vibepaper $(git -C "$HERE" rev-parse --short HEAD)"
GOT=$(python3 -c 'import tomllib,sys; print(tomllib.load(open(sys.argv[1],"rb"))["update"].get("build", "没有"))' "$S/qing.toml")
[ "$GOT" = "$WANT" ] || wrong "构建记录是「${GOT}」，该是「${WANT}」：重跑 product/pack-kindle.sh"
mkdir -p "$REL"
PREV="$REL/kindlepw1/$CH.json"
( cd "$QINGOS" && cargo run -q -p qdevice -- ota release "$S" "$REL" --channel "$CH" --key "$KEY" $([ -f "$PREV" ] && echo --prev "$PREV") )
echo "发布写在 ${REL}（通道 ${CH}）。设备的 [update] url 是 https://updates.korekore.ai/vibepaper：这份发布要传到那里设备才取得到（docs/ota.md，还没做）"
