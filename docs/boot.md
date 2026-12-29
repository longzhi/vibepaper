# 在 Kindle 上起 VibePaper

2026-11-28 在真机上验过。不写出厂的分区：从出厂系统里用 kexec 跳进主线内核，QingOS 在内存里跑。重启 Kindle 就回到出厂系统。
板子的内核、设备树、引导在 qingos 的 `image/board/kindlepw1/`，那里的 README 写了怎么起、怎么看日志和踩过的坑。

## 一条命令

Kindle 在出厂系统里，USBNetwork 开着（docs/jailbreak.md），插着 USB 线：

```sh
product/kindle-boot.sh           # 起
product/kindle-boot.sh --files   # 先重传 out/kindlepw1 里的内核和根文件系统，再起
```

二十多秒后屏上是 VibePaper 的家。电脑上 `http://192.168.7.1/` 是控制台。

## 开机自己进 VibePaper

2026-11-30 在真机上验过。出厂系统开机后自己跳进 QingOS。不写出厂的分区。

装（Kindle 在出厂系统里，USBNetwork 开着）：把 `kernel/kexec/boot.sh` 放到用户盘的 `vp/boot.sh`，
把 `kernel/kexec/auto.sh` 放成用户盘的 `usbnet/bin/emergency.sh`。下次开机就自己跳。

- 从按重启到 QingOS 起来，量到 73 秒。大部分时间是出厂系统在开机。
- 想留在出厂系统：在用户盘上建一个空文件 `vp/STAY`。
- QingOS 连着 6 次起不来（两个槽各 3 次），设备也留在出厂系统。这时跑一次 `product/kindle-boot.sh`，或者把 `vp/boot.env` 里两个次数改回 3。
- 关掉：删 `usbnet/bin/emergency.sh`。
- 钩子的记录在 `vp/auto.log`。没跳时设备可能停在 U 盘模式，在电脑上能直接读它。
- 还没有：QingOS 里「回 Kindle 系统」的入口；上电直接进 QingOS（要写 eMMC 的内核分区，没做）。

从网页装的设备（web/README.md）多三样：`vp/getfw.sh` 取这台的波形文件和 Wi‑Fi 固件，写成 `vp/fw.cpio`；有 `vp/USB_STAYS` 时，插着充电的 USB 线开机就留在出厂系统。没在真机上验。

## 文件

都在 Kindle 用户盘的 `vp/` 目录（出厂系统里是 `/mnt/us/vp/`）：

| 文件 | 是什么 | 从哪来 |
|---|---|---|
| `kexec-mod.ko`、`kload` | 出厂内核用的 kexec 模块和装载程序 | qingos 的 `image/board/kindlepw1/README.md` |
| `boot.img` | 主线内核、第一段引导、设备树，8 MB | qingos 的 `image/board/kindlepw1/build.sh` |
| `rootfs.cpio.gz` | QingOS 的根文件系统，24 MB | `product/pack-kindle.sh` |
| `state.img` | 状态盘，ext4，64 MB。登录、设置、账本 | 第一次放一份空的 |

## 根文件系统

```sh
QINGOS=<qingos 的目录> product/pack-kindle.sh
```

- 产物：`out/kindlepw1/rootfs.cpio.gz`，23 MB。当 initramfs 接在内核后面。
- 里面有 qinit、qing、微信读书、机型 `machine/kindlepw1` 的配置、字体。没有 shell。
- 字体在根文件系统的 `/usr/share/qing/fonts`。设备上还没有给数据盘的分区。
- 状态盘是用户盘上的 `vp/state.img`。没有这个文件时，账本、设置、登录都在内存里，重启就没。
- 调试用的那份：`VP_BUSYBOX=<静态的 armhf busybox> product/pack-kindle.sh` 再出 `rootfs-debug.cpio.gz`。
  内核命令行加 `qing.exec=/debug/busybox,telnetd,-l,/debug/sh` 就有 telnet。

## 内核命令行

`rdinit=/init qing.dev=1 qing.rotate=270`（写在板子的设备树里）

- `qing.dev=1`：开发者模式。控制台才给看屏（`GET /api/screen`）和点屏（`POST /api/touch`）。
- `qing.rotate=270`：面板竖着用要转 270 度。转 90 度是倒的（dragon 在真机上看到的）。
- `qing.usbhost=<地址>`：把调试线上电脑那头的网卡地址固定下来。macOS 锁屏时不给没见过的网卡起名字。
- `qing.proxy=http://192.168.7.100:8888`：经 USB 线借电脑的网（`product/tether.py`）。有了 Wi‑Fi 就去掉。

## 连上它

- QingOS 把 USB 口配成调试线（qingos 的 ADR 0055）：设备是 192.168.7.1，电脑从设备拿地址。
- 浏览器开 `http://192.168.7.1/` 是控制台。调试期间口令固定是机型配置里的那个。
- qinit 自己喂看门狗，30 秒超时。运行时卡死，设备复位回出厂系统。

## 没有 Wi‑Fi 时借电脑的网

板子的 Wi‑Fi 还没通时，设备可以经调试线走电脑上的代理。只在开发者模式下认。

- 电脑上：`python3 product/tether.py`。它听 8888，只收调试线网段来的连接。
- 内核命令行加：`qing.proxy=http://192.168.7.100:8888`。192.168.7.100 是设备发给电脑的地址。
- 设备的时钟也从代理拿：设备没有走着的时钟，不对时 HTTPS 的证书验不过。

## 内核要开的选项

除了板子自己的驱动，QingOS 要这些：
`BLK_DEV_INITRD` `RD_GZIP` `DEVTMPFS` `TMPFS` `UNIX98_PTYS` `MULTIUSER` `FUTEX` `EPOLL` `EVENTFD` `TIMERFD` `SIGNALFD` `AIO` `SHMEM`
`POSIX_TIMERS` `HIGH_RES_TIMERS` `INOTIFY_USER` `FHANDLE` `MEMBARRIER` `RSEQ` `CGROUPS` `MEMCG` `CGROUP_PIDS` `NAMESPACES` `NET_NS` `PID_NS` `UTS_NS`
`UNIX` `INET` `PACKET` `INPUT_EVDEV` `DRM` `EXT4_FS` `VFAT_FS` `BLK_DEV_LOOP` `SQUASHFS` `SQUASHFS_ZLIB` `RTC_CLASS` `WATCHDOG` `COMPAT_32BIT_TIME`。
调试线要 `CONFIGFS_FS` `USB_CONFIGFS` `USB_CONFIGFS_NCM` `USB_CONFIGFS_ACM`。Wi‑Fi 要 `CFG80211` `CFG80211_WEXT` `ATH6KL` `ATH6KL_SDIO`。

## 验过的

- 真机（2026-11-28）：开机 20 秒亮屏；家上有钟和「微信读书」；从控制台点进 app、点登录，屏上出了微信读书的二维码；电子纸每次更新都完成；状态盘挂上；时间从电脑拿到。
- dragon 在真机上看到过画面（转 90 度时是倒的，后来改成 270 度）。改完以后的方向、清晰度、手指点屏，还等他看。
- QEMU 的 armv7 里：同一份根文件系统开机、对着假的服务端登录、读书、翻页都通。

## 以后要做

- 上电直接进 VibePaper，不经过出厂系统。QingOS 里加「回 Kindle 系统」。
- Wi‑Fi 连上以后去掉 `qing.proxy`。
- 交给人用以前：去掉 telnet（`qing.exec`），控制台的口令改回随机。
