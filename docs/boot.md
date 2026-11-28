# 在 Kindle 上起 VibePaper

现在的做法不写 eMMC：从出厂系统里用 kexec 跳进主线内核，根文件系统整个在内存里。重启就回到出厂系统。
内核、设备树、kexec 模块由另一个会话在做，放在 `~/kindle-pw1/work/board/`，还没收进仓库。这一页只写 QingOS 这头。

## 根文件系统

```sh
QINGOS=<qingos 的目录> product/pack-kindle.sh
```

- 产物：`out/kindlepw1/rootfs.cpio.gz`，23 MB。当 initramfs 接在内核后面。
- 里面有 qinit、qing、微信读书、机型 `machine/kindlepw1` 的配置、字体。没有 shell。
- 字体在根文件系统的 `/usr/share/qing/fonts`。设备上还没有给数据盘的分区。
- 状态盘没有：账本、设置、登录的 cookie 都在内存里，重启就没。
- 调试用的那份：`VP_BUSYBOX=<静态的 armhf busybox> product/pack-kindle.sh` 再出 `rootfs-debug.cpio.gz`。
  内核命令行加 `qing.exec=/debug/busybox,telnetd,-l,/debug/sh` 就有 telnet。

## 内核命令行

`init=/init qing.dev=1`

- `qing.dev=1`：开发者模式。控制台才给看屏（`GET /api/screen`）和点屏（`POST /api/touch`）。
- 屏的方向反了：加 `qing.rotate=270`，或者改机型配置的 `rotate`。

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

- 这份根文件系统接在 QEMU virt 的 armv7 内核后面开机：屏 1024×758 转 90° 成 758×1024，家上有钟和「微信读书」按钮。
- 调试用的那份在 QEMU 里 telnet 进得去。
- 真机上还没验。

## 以后要做

- 状态盘：可以借出厂系统的第三分区（卷标 `LocalVars`，ext3，空 33 MB）下的一个目录，内核命令行 `qing.state=LocalVars:qing-state`。
  qinit 已经会这个。数据盘（16 MB）也能放在那里。这要写 eMMC，先和 dragon 说。
- 开机自己进 VibePaper：现在每次要从出厂系统里手动 kexec。
