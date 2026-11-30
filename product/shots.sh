#!/usr/bin/env bash
# 在开发机上把 VibePaper 的每一屏画成图，对设计稿用。不用 QEMU，几秒钟。
# 图在 out/shots/：vp-*.png 是家、睡着、系统的页；app-*.png 是微信读书的页（假服务端的数据）。
#   product/shots.sh
# 要 qingos 的字体（qingos 那边跑过 image/get-fonts.sh）。SDK 用本地的那份（.cargo/sdk-local.toml，见 docs/ui.md）。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$HERE/..
QINGOS=${QINGOS:-$HERE/../../qingos}
OUT=$ROOT/out/shots
mkdir -p "$OUT/pages"
CFG=()
[ -f "$ROOT/.cargo/sdk-local.toml" ] && CFG=(--config "$ROOT/.cargo/sdk-local.toml")
# app 交的页和两张卡（JSON）。
(cd "$ROOT" && WEREAD_DUMP=$OUT/pages cargo "${CFG[@]}" test -q -p weread dump 2>/dev/null >/dev/null)
(cd "$ROOT" && READER_DUMP=$OUT/pages cargo "${CFG[@]}" test -q -p reader dump 2>/dev/null >/dev/null)
# 机型和产品的配置接在一起，和镜像里的一样。
cat "$ROOT/machine/${VP_MACHINE:-kindlepw1}/qing.toml" "$HERE/qing.toml" > "$HERE/.shots.toml"
QCFG=()
[ -f "$QINGOS/.cargo/sdk-local.toml" ] && QCFG=(--config "$QINGOS/.cargo/sdk-local.toml")
cd "$QINGOS"
QING_PRODUCT=$HERE/.shots.toml QING_CARDS=$OUT/pages/card-now.json,$OUT/pages/card-recent.json QING_PAGE_NAME=vp QING_SHOTS=$OUT \
  cargo "${QCFG[@]}" test -q -p qscreen product_home_from_files >/dev/null
QING_PRODUCT=$HERE/.shots.toml QING_CARDS=$OUT/pages/card-now-out.json QING_PAGE_NAME=vp-out QING_SHOTS=$OUT \
  cargo "${QCFG[@]}" test -q -p qscreen product_home_from_files >/dev/null
for n in login shelf reader toc reader-waiting reader-failed search found found-waiting book reader-shelf reader-shelf-empty reader-reader reader-toc; do
  QING_PAPER=1 QING_PAGE=$OUT/pages/$n.json QING_PAGE_NAME=app-$n QING_SHOTS=$OUT cargo "${QCFG[@]}" test -q -p qscreen app_page_from_file >/dev/null
done
QING_PAPER=1 QING_PAGE_EXIT=1 QING_PAGE=$OUT/pages/reader.json QING_PAGE_NAME=app-reader-bar QING_SHOTS=$OUT cargo "${QCFG[@]}" test -q -p qscreen app_page_from_file >/dev/null
ls "$OUT"/*.png
