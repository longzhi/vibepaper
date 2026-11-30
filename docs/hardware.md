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
| 分区以前 | 0 | 32 MB | 两个出厂内核在这一段，见下面「引导」 |
| `mmcblk0p1` | 65536 | 350 MB | 出厂系统，ext3，只读挂载 |
| `mmcblk0p2` | 782336 | 64 MB | 没挂载。ext 的文件系统，用了 26 MB。多半是诊断系统，没挂开看 |
| `mmcblk0p3` | 913408 | 64 MB | `/var/local`，ext3。波形文件在这里 |
| `mmcblk0p4` | 1044480 | 1366 MB | 用户盘，FAT32。插 USB 时看到的就是它 |

## 引导

2026-11-30 从备份里只读地查的，没动设备。备份在仓库外。

- 引导程序是 U-Boot 2009.08-lab126，在 eMMC 的启动分区（Linux 里的 `mmcblk0boot0`）。`mmcblk0boot1` 是空的。
- 第一段的头里没有签名（CSF 是 0）。启动内核时只算 uImage 的校验和。fastboot 的 `getvar secure` 写死回 `no`。所以它不验内核的签名。
- 内核有两个位置，都在用户区里、分区以前，都是 uImage，各 4.4 MB，都是 `Linux-2.6.31-rt11-lab126`：

  | 位置 | 引导程序怎么起 |
  |---|---|
  | `0x41000` | 正常的内核，`bootm 0x41000` |
  | `0xE41000` | 诊断的内核，`bootcmd_diags=bootm 0xE41000`。到下一段数据有 14 MB |

- 选哪个看一个变量 `bootmode`，存在 `mmcblk0boot0` 的 `0x3f000` 到 `0x41000`（序列号也在这一段）。现在的值是 `main`。
  认的值：`main`、`diags`、`fastboot`、`factory`、`reset`。日志里的「BOOTMODE OVERRIDE」只是说这个变量盖掉了默认的命令。
- **引导程序没有自动退回**：没有按键、没有计数。内核起不来，看门狗复位以后它照 `bootmode` 再起同一个。`failbootcmd=panic`。
  所以 `bootmode` 指着一个起不来的内核时，只能从串口（115200，1.8 V，自动启动前有 1 秒可以打断）改回来。
- 引导程序里有 fastboot（走 USB）。要 `bootmode=fastboot` 才进，所以它救不了「内核起不来」的情况。

## 电子纸的波形文件

- 在 `/var/local/eink/panel/`：一个 `.wbf`（99,668 字节）和一个 `.wrf`（1,539,711 字节）。
- 拷到了 `~/kindle-pw1/eink/`，MD5 和设备上的一致。
- 波形文件每台设备不一样，不进仓库。
- `.wrf` 就是主线那份电子纸驱动要的格式，原样当 `epdc.fw` 用。核对的过程在 [waveform.md](waveform.md)。

## Wi‑Fi 的固件

- 出厂系统里有 AR6003 的固件和这台的校准数据。从备份里取出来了，在 `~/kindle-pw1/wifi-fw/`，不进仓库。
- 主线的 ath6kl 驱动要哪几个文件、怎么对应，在 [wifi.md](wifi.md)。

## 还没核对的

- `mmcblk0p2` 里是不是诊断系统（要挂开看）。主线内核从 U-Boot 冷启动行不行（现在只从出厂内核 kexec 起过）。
- `papyrus` 具体是哪个型号的芯片。
- 前光用哪一路 PWM。
- 内核日志的开机部分。读的时候环形缓冲已经被温度的消息占满。
