# VibePaper — 给接手会话的交接

VibePaper 是一台电子纸设备，系统是 QingOS。第一台硬件是 Kindle Paperwhite 第一代。
设备的人是 dragon，用中文沟通。系统在平级的 `../qingos`，先读它的 AGENTS.md 和 docs/ARCHITECTURE.md。
语言规范和铁规矩照 qingos 的那一份。

## 这个仓库放什么

照 qingos 的 ADR 0047：
- 这里放产品的东西：机型（`machine/`）、产品配置（`product/`）、app、到货步骤、越狱和硬件的记录。
- 板子（内核、设备树、引导）放在 qingos 的 `image/board/`。板子的名字定为 `kindlepw1`，还没建。
- qingos 不认这个仓库。这里的脚本调 qingos 的工具出镜像。

## 铁规矩

- **写 eMMC 的任何分区以前，先确认备份在**：`~/kindle-pw1/backup/mmcblk0.img`。
- **Kindle 保持飞行模式**，不连 Wi‑Fi，不升级固件。
- **备份、波形文件、序列号、板号、MAC 地址不进仓库，不进日志**。它们在 `~/kindle-pw1/`。
- **来源不明的文件由 dragon 下载**。会话可以核对大小和校验和。
- 内核只用主线。新功能先在 QEMU 里验。
- **发布只用 QingOS 的标签 `vX.Y.Z`，不用 main**（qingos 的 ADR 0089）。平时开发不限。
  1. 在 qingos 的 `docs/RELEASES.md` 里选一版，把 `version` 和 `rev` 一起写进 `product/qingos.toml`。
  2. `rev` 用 `git -C ../qingos rev-parse 'vX.Y.Z^{commit}'` 取，`^{commit}` 不能省。
  3. 用停在这个标签上的 qingos 目录出镜像（`QINGOS=<目录>`），在 QEMU 里验过再发。
  `product/release.sh` 会核对，不对就停。不要绕过它。它查不了 `boot.img`：那份也要用同一个目录出。

## 现在到哪了（2026-11-28 晚）

- **VibePaper 在真机上跑起来了**：主线内核 7.3 经 kexec 从出厂系统里起来，QingOS 在内存里跑，电子纸上画出了家和微信读书的页。
  不写出厂的分区，重启 Kindle 就回到出厂系统。做法在 docs/boot.md，一条命令：`product/kindle-boot.sh`。
- 板子在 qingos 的 `image/board/kindlepw1/`（设备树、内核补丁、引导、README）。内核不是厂商的。
- 主线内核下认到的：电子纸（1024×758，转 270 度竖着用）、触摸、Wi‑Fi 芯片（固件装上了，有 `wlan0`）、eMMC、USB 调试线、前光（没试亮度）。
- 微信读书 app 在 `apps/weread/`，用 Pulley 解释着跑。真机上走到了登录：屏上出了微信读书给的二维码。扫码以后的书架、读书、翻页只对着假的服务端验过。
- 联网现在走 USB 线借 Mac 的网（`product/tether.py`，内核命令行 `qing.proxy=`）。Wi‑Fi 还没在这块芯片上连过。
- 状态盘是用户盘上的 `vp/state.img`：登录和设置重启后还在。
- 在线升级做了（11-28），机制和 VibePlay 一样：两个槽、签名的发布清单、三次起不来退回。真机上升级和退回都验过。
  发布现在放在这台 Mac 上，经借网的代理给设备。做法和限制在 docs/ota.md。
- 备份：整个 eMMC 在 `~/kindle-pw1/backup/`。波形文件、Wi‑Fi 固件在 `~/kindle-pw1/`，不进仓库。

## 界面（2026-11-29 重做）

界面照 qingos 的 ADR 0062（GUI 的概念）重做了，照的是 claude.ai 上的设计稿「VibePaper 的界面」（15 张屏）。
- 做法和每一屏归谁，写在 docs/ui.md。先读它。
- 代码合进了三个仓库的 main（2026-11-29）：qingos-sdk 的 PR 7、qingos 的 PR 246、这个仓库的 main。出镜像不用再带本地的 SDK。
- 开发机上画图对设计稿：`product/shots.sh`。
- 新的界面在 QEMU 和真机上验到哪一步，写在 docs/ui.md 的最后。

## 还没做、没验的

1. **人的眼睛和手**：屏上的方向和清晰度、手指点屏，都只有 dragon 能验。会话只能看 QingOS 自己截的屏和中断计数。
2. **真账号**：扫码登录以后的书架、章节、翻页、进度。要查的事列在 docs/weread.md 的最后。
3. **Wi‑Fi**：QingOS 自己做握手（不用 wpa_supplicant），没在 ath6kl 上试过。MAC 地址是校准数据里的默认值，要从出厂系统的 idme 读真的。
4. **开机自己进 VibePaper**：11-30 做了第一档，出厂系统开机后自己跳（docs/boot.md）。没做：上电直接进、QingOS 里「回 Kindle 系统」的入口、关机后按电源键开机这条路没人验过。
5. **电**：电池电量、电源键、合盖、休眠都没驱动。屏不动时处理器也不休眠。
6. **残影**：整屏更新才用带闪的全刷。局部更新多了以后的残影没看过。
7. 镜像里的内核命令行带着这台 Mac 的地址（`qing.usbhost`、`qing.proxy`）和 telnet。交给人用以前去掉。

## 目录

- docs/hardware.md：芯片、分区、波形文件在哪。
- docs/jailbreak.md：越狱、连上、备份的做法和坑。
- docs/waveform.md：电子纸的波形文件怎么用。docs/wifi.md：Wi‑Fi 的驱动和固件。两份都没在设备上验。
- docs/boot.md：怎么把 VibePaper 起到 Kindle 上。
- docs/ota.md：在线升级怎么发、设备怎么装、现在的限制。
- docs/weread.md：微信读书 app 怎么做的、怎么验。docs/weread-research.md 是接口的调研。
- docs/reader.md：读书 app（读自己传进来的 EPUB、TXT）怎么做的、书怎么传、现在的限制。
- docs/site.md：网页安装（12-29 做的）。网页在仓库 longzhi/vibepaper-site，推代码就部署到 Cloudflare Pages。安装文件怎么出、发布以前要在真机上验的五件事写在这里。没在真机上走过，没发布。
- apps/weread/：微信读书 app。apps/reader/：读书 app。crates/pagetext/：两个 app 共用的取段（分屏归系统的长文字控件）。machine/：机型。product/：产品配置、出镜像和在 Mac 上跑的脚本。
