# 硬件：Kindle Paperwhite 第一代

2026-11-28 从出厂系统（固件 5.3.3）里经 ssh 读到。原始输出在仓库外：`~/kindle-pw1/info/`。
序列号、板号、MAC 地址不写在这里。

## 核对过的

| 项 | 值 | 从哪读的 |
|---|---|---|
| 机身 | `EY21`，Wi‑Fi 版，序列号前四位 `B024` | 机身、`/proc/cpuinfo` |
| 板子的名字 | `Amazon.com MX50 YOSHIME Board`，Revision `50011` | `/proc/cpuinfo` |
| 处理器 | i.MX50，一个 Cortex‑A8（part `0xc08`，rev 5），有 NEON 和 VFPv3 | `/proc/cpuinfo` |
| 内存 | 256 MB（`MemTotal` 256192 kB） | `/proc/meminfo` |
| 存储 | eMMC，1,967,128,576 字节，3,842,048 个扇区 | `fdisk -lu` |
| 出厂内核 | `2.6.31-rt11-lab126`，2013-01-08 编 | `/proc/version` |
| 串口 | `ttymxc0`，115200 | `/proc/cmdline` |
| 屏 | 758×1024，8 位灰度，面板类型 `E60` | `/proc/cmdline`、`/sys/class/graphics/fb0` |
| 电子纸控制器 | i.MX 自带的 EPDC，驱动 `mxc_epdc_fb`，还用了 `mxc-pxp` | `lsmod`、`/sys/bus/platform` |
| 电子纸的电源 | `papyrus`，I2C 1 号总线，地址 `0x68` | `/sys/bus/i2c` |
| 主电源芯片 | MC13892，接在 SPI 上（`spi3.0`） | `/sys/bus/platform` |
| 电量计 | `Yoshi_Battery`，I2C 1 号总线，地址 `0x55` | `/sys/bus/i2c` |
| 触摸 | Cypress `cyttsp`，I2C 2 号总线，地址 `0x24` | `/sys/bus/i2c`、`/proc/bus/input/devices` |
| Wi‑Fi | Atheros AR6003，接在 SDIO 上（`mmc0`） | `/lib/modules`、`/sys/bus/sdio` |
| 前光 | 平台设备 `yoshime_fl`，旁边有 `mxc_pwm.0` | `/sys/bus/platform` |
| 合盖 | 平台设备 `yoshime_hall` | `/sys/bus/platform` |
| USB | `fsl-usb2-udc`，只做设备这头 | `lsmod` |

出厂的内核命令行：

```
consoleblank=0 rootwait ro ip=off root=/dev/mmcblk0p1 quiet eink=fslepdc video=mxcepdcfb:E60,bpp=8,x_mem=4M mem=256M console=ttymxc0,115200
```

## 分区

| 分区 | 起始扇区 | 大小 | 内容 |
|---|---|---|---|
| 分区以前 | 0 | 32 MB | 引导程序和内核在这一段（还没拆开看） |
| `mmcblk0p1` | 65536 | 350 MB | 出厂系统，ext3，只读挂载 |
| `mmcblk0p2` | 782336 | 64 MB | 没挂载。多半是 diags，没核对 |
| `mmcblk0p3` | 913408 | 64 MB | `/var/local`，ext3。波形文件在这里 |
| `mmcblk0p4` | 1044480 | 1366 MB | 用户盘，FAT32。插 USB 时看到的就是它 |

## 电子纸的波形文件

- 在 `/var/local/eink/panel/`：一个 `.wbf`（99,668 字节）和一个 `.wrf`（1,539,711 字节）。
- 拷到了 `~/kindle-pw1/eink/`，MD5 和设备上的一致。
- 波形文件每台设备不一样，不进仓库。
- `.wrf` 就是主线那份电子纸驱动要的格式，原样当 `epdc.fw` 用。核对的过程在 [waveform.md](waveform.md)。

## Wi‑Fi 的固件

- 出厂系统里有 AR6003 的固件和这台的校准数据。从备份里取出来了，在 `~/kindle-pw1/wifi-fw/`，不进仓库。
- 主线的 ath6kl 驱动要哪几个文件、怎么对应，在 [wifi.md](wifi.md)。

## 还没核对的

- 引导程序是什么，有没有 fastboot。要看 eMMC 前 32 MB。
- `mmcblk0p2` 里是不是 diags。
- `papyrus` 具体是哪个型号的芯片。
- 前光用哪一路 PWM。
- 内核日志的开机部分。读的时候环形缓冲已经被温度的消息占满。
