# 电子纸的波形文件：Kindle 自己的 .wrf 可以直接用（2026-11-28）

结论：把 `~/kindle-pw1/eink/panel/` 里的 `.wrf` 原样放成 `/lib/firmware/imx/epdc/epdc.fw`，不用转换。
这是对着文件和驱动源码核对的，还没在设备上验。

## 怎么核对的

驱动是 akemnade/linux 分支 kobo/drm-merged-7.1 的 `drivers/gpu/drm/mxc-epdc/epdc_waveform.c`，函数 `mxc_epdc_prepare_waveform`：

- 文件头 48 字节（`struct waveform_data_header`）。第 38 个字节是 `trc`，温度段数减一。
- 头后面是 `trc + 1` 个字节的温度界，再跳过 1 个字节。
- 剩下的整段拷进 EPDC 用的内存。也就是从偏移 `48 + (trc + 1) + 1` 开始。

Kindle 的 `.wrf`（1,539,711 字节）：

- 头 48 字节和 `.wbf` 的一模一样。`trc = 13`，`mc = 7`（8 种波形模式），`luts = 0`（驱动因此用 4 位像素，16 级灰）。
- 温度界 14 个：0 3 6 9 12 15 18 21 24 27 30 33 38 43，后面一个字节是 48。
- 偏移 63 起是 8 个 64 位的偏移：64、349728、…，递增，都在文件里。第一个是 64，正好是 8 个模式乘 8 字节。
  每个模式下面又是 14 个 64 位的偏移，一个温度段一个。这就是 NXP 驱动要的格式。
- `.wbf` 在偏移 63 以后是另一种东西（E Ink 的原始格式，带波形的名字 `V220_C204_WR8A01_ED060XC3T1`），不能直接用。

面板是 E Ink 的 ED060XC3T1。

## 驱动里要注意的

- 驱动把模式号写死了：init 0、DU 1、GC4 3、GC8 2、GC16 2、GC32 2。lab126 的波形里 0 是 INIT、1 是 DU、2 是 GC16，对得上。
- 驱动的每次更新都是局部刷新、自动选波形。它没有给用户态「整屏刷一次」的口子，残影要靠以后加。
- 驱动只认 XRGB8888，靠 DIRTYFB 收变了的矩形。qingos 的 qscreen 就是 XRGB8888 加 DIRTYFB，不用改就对得上。
- 驱动要三个稳压器：`DISPLAY`、`VCOM`、`V3P3`。兼容名只有 `fsl,imx-epdc`。
- VCOM 的值每块面板不一样。出厂系统里能读到：`idme` 里或 `/sys` 下 papyrus 的 vcom。上主线以前先在出厂系统里读出来记下。
