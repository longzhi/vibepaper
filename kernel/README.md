# 内核：Kindle Paperwhite 第一代

[English below](#kernel-kindle-paperwhite-1)

这里是出 `boot.img` 要的全部源码。内核是 Linux 主线 7.3 加六个补丁，不用厂商内核。

| 文件 | 是什么 |
|---|---|
| `patches/0001` | 电子纸驱动 mxc-epdc。主线没有。取自 Andreas Kemnade 的树 `akemnade/linux` 的 `kobo/drm-merged-7.1`，没有改 |
| `patches/0002` | i.MX50 的电子纸时钟 |
| `patches/0003` | 电子纸驱动支持第一代控制器（i.MX50 的 EPDC v1） |
| `patches/0004` | 把内核日志写进出厂内核会打印的那块内存。没有串口时靠它看日志 |
| `patches/0005` | 触摸驱动 cyttsp 每帧补发「按下、抬起」 |
| `patches/0006` | 电源芯片 MC13892：电源键读设备树，加断电 |
| `imx50-amazon-celeste.dts` | 设备树 |
| `kernel.config` | 接在 `imx_v6_v7_defconfig` 后面的配置 |
| `stage1/init` | 第一段引导：挂用户盘，把根文件系统解到内存 |
| `kexec/boot.sh` | 选槽的脚本，在出厂系统里跑 |
| `kexec/auto.sh` | 开机钩子：出厂系统开机后自己跑选槽的脚本 |
| `kexec/getfw.sh` | 在出厂系统里取这台的波形文件和 Wi‑Fi 固件，打成 `vp/fw.cpio`。只给通用的 `boot.img` 用 |
| `kexec/kload.c` | 把 `boot.img` 交给 kexec 模块的小程序 |
| `build.sh` | 出 `boot.img` |

出厂内核 2.6.31 没开 kexec。kexec 模块来自 `katadelos/eink-emulator` 的 `kindle-kexec/module/linux-2.6.31`，源码在那个仓库。

## 出 boot.img

在 Linux 容器里：

```sh
EPDC_FW=<这台的 .wrf> WIFI_FW=<固件目录> BUSYBOX=<静态的 armhf busybox> kernel/build.sh <输出目录>
```

- 波形文件每台设备不一样。它在出厂系统的 `/var/local/eink/panel/*.wrf`。见 [docs/waveform.md](../docs/waveform.md)。
- Wi‑Fi 的固件在出厂系统里。怎么取、怎么改名见 [docs/wifi.md](../docs/wifi.md)。
- 这两样编在 `boot.img` 里面，所以这样出的只能给这一台用。
- `GENERIC=1` 出通用的一份：不要这两样，由设备上的 `kexec/getfw.sh` 取，经 initrd 交进来。QEMU 里验过固件交得进来，没在真机上验。网页安装用它（[web/README.md](../web/README.md)）。

## 许可证

`patches/`、`imx50-amazon-celeste.dts`、`kernel.config` 是 Linux 内核的改动，按 GPL-2.0。
这个目录里别的文件和仓库别的部分一样，按 MIT。

# Kernel: Kindle Paperwhite 1

This directory holds every source file you need to build `boot.img`. The kernel is mainline Linux 7.3 plus six patches. No vendor kernel.

- `patches/0001`: the mxc-epdc e-paper driver, taken unchanged from Andreas Kemnade's tree (`akemnade/linux`, branch `kobo/drm-merged-7.1`). Mainline does not have it.
- `patches/0002`, `0003`: EPDC clocks and EPDC v1 support for the i.MX50.
- `patches/0004`: writes the kernel log to the memory area that the stock kernel prints after a reset. This is how you read logs without a serial port.
- `patches/0005`: the cyttsp touch driver reports button touch events.
- `patches/0006`: MC13892 power key from the device tree, and power-off.
- `imx50-amazon-celeste.dts`, `kernel.config`: device tree and config fragment (on top of `imx_v6_v7_defconfig`).
- `stage1/init`, `kexec/boot.sh`, `kexec/kload.c`: first-stage init, slot selection script (runs in the stock system), and the loader for the kexec module.

The stock 2.6.31 kernel has no kexec. The kexec module comes from `katadelos/eink-emulator` (`kindle-kexec/module/linux-2.6.31`).

Build in a Linux container:

```sh
EPDC_FW=<your .wrf file> WIFI_FW=<firmware dir> BUSYBOX=<static armhf busybox> kernel/build.sh <out dir>
```

The waveform file and the Wi‑Fi firmware come from your own device. They are built into `boot.img`, so that image fits one device only. With `GENERIC=1` the image holds neither: `kexec/getfw.sh` collects both files on the device and passes them as an initrd. The web installer uses that image. It is not verified on a device yet.

License: `patches/`, the device tree and `kernel.config` are changes to the Linux kernel and are GPL-2.0. The other files here are MIT, like the rest of the repository.
