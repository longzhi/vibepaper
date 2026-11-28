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

## 现在到哪了（2026-11-28）

- 设备：越狱了，装了 USBNetwork，能经 USB 线 ssh 进去。做法在 docs/jailbreak.md。
- 备份：整个 eMMC 备份在 `~/kindle-pw1/backup/`，校验和在同一个目录的 `SHA256SUMS`。波形文件在 `~/kindle-pw1/eink/`。
- 硬件：芯片和分区查清了，在 docs/hardware.md。
- QingOS 这头：架构 `armv7` 在 QEMU 里开机，验收过。在 qingos 的分支 `claude/awesome-bouman-523a21`，PR longzhi/qingos#237，还没合。
- 微信读书 app 写好了，在 `apps/weread/`。对着假的服务端全跑通了，真账号还没试。做法和没验过的事在 docs/weread.md。
- 机型在 `machine/`：`qemu`（32 位 ARM 的 virt）和 `kindlepw1`（真设备，没在设备上验）。两个都带电子纸用的黑白主题。
- 产品配置在 `product/`。`product/build.sh` 出 armv7 的镜像，放在 `out/armv7/`。`product/run.sh` 在 Mac 上开窗口跑它。
- `product/pack-kindle.sh` 出真机用的根文件系统。怎么在设备上起，在 docs/boot.md。
- 这份镜像在 QEMU 里验过：开机、点开微信读书、出二维码；对着假的服务端登录、读书、翻页。

## 接下来的顺序

1. **看 eMMC 前 32 MB**：从备份里拆出引导程序和内核。定引导程序是什么，有没有 fastboot。
2. **看 `mmcblk0p2`**：是不是 diags。
3. **定怎么起自己的内核**。三条路在 qingos 的 docs/research/kindle-handoff.md 第 5 步。
   现在多一条：出厂系统里有 root，可以先试 `kexec`（要查出厂内核开没开）。
4. **串口**。动引导以前要有。要 1.8 V 电平，接以前先量电压。
5. **内核**：在 qingos 加板子 `kindlepw1`，写设备树。主线里可以照 Kobo Aura 和 Kindle 4 的。
6. **电子纸**：最大的工作。主线没有 i.MX 电子纸控制器的驱动。
7. **触摸、前光、Wi‑Fi**：芯片在 docs/hardware.md。
8. 板子能开机以后，在这里加 `machine/` 和 `product/`。

## 目录

- docs/hardware.md：芯片、分区、波形文件在哪。
- docs/jailbreak.md：越狱、连上、备份的做法和坑。
- docs/waveform.md：电子纸的波形文件怎么用。docs/wifi.md：Wi‑Fi 的驱动和固件。两份都没在设备上验。
- docs/weread.md：微信读书 app 怎么做的、怎么验。docs/weread-research.md 是接口的调研。
- apps/weread/：微信读书 app。machine/：机型。product/：产品配置、出镜像和在 Mac 上跑的脚本。
