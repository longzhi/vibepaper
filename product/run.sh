#!/usr/bin/env bash
# 在 Mac 上开一个窗口跑 VibePaper（QEMU，32 位 ARM）。屏照 Kindle 的 758×1024，鼠标点就是触摸。
# 先出镜像：product/build.sh。登录的 cookie 存在 out/armv7/qing-state.img 里，下次开还在。
#
#   product/run.sh            # 连真的微信读书：点「微信读书」→「登录」，用手机上的微信扫窗口里的码
#   product/run.sh fake       # 连假的服务端（apps/weread/tools/fake_server.py）：不要账号，看整条路
#
# 这个终端是串口：/quit 关机。卡住了按 Ctrl-A 再按 X。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
QINGOS=${QINGOS:-$HERE/../../qingos}
OUT=$HERE/../out/armv7
[ -f "$OUT/zImage" ] || { echo "还没有镜像：先跑 product/build.sh" >&2; exit 1; }
# macOS 自带的 bash 太旧，qingos 的脚本要新的（brew install bash）。
export PATH=/opt/homebrew/bin:$PATH
if [ "${1:-}" = fake ]; then
  FX=$HERE/../out/fixtures
  mkdir -p "$FX"
  (cd "$HERE/.." && WEREAD_FIXTURES=$FX cargo test -q -p weread dump_fixtures_for_fake_server >/dev/null)
  python3 "$HERE/../apps/weread/tools/fake_server.py" "$FX" 8765 &
  trap 'kill $! 2>/dev/null' EXIT
  export QING_CAP_ENV="WEREAD_BASE=http://10.0.2.2:8765"
fi
cd "$QINGOS"
ARCH=armv7 QING_OUT=$OUT QING_SCREEN=758x1024 QING_DISPLAY=${QING_DISPLAY:-cocoa} QING_CONSOLE_PORT=${QING_CONSOLE_PORT:-8098} image/run.sh
