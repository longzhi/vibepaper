# VibePaper

[English](README.en.md)

VibePaper 让老的电子纸阅读器接着用。系统是 QingOS，内核是 Linux 主线。
第一台硬件是 Kindle Paperwhite 第一代（2012 年，256 MB 内存）。

它不改写 Kindle 出厂的任何分区。重启设备，就回到原厂的 Kindle。

## 能做什么

- **微信读书**：扫码登录、书架、搜索、目录、翻页、进度同步、整本下载后离线读。
- **读书**：读自己传进来的 EPUB、TXT、MOBI、AZW3，不联网。
- 连 Wi‑Fi、调前光、换行距和字体、电源键开机和关机。
- 在线升级：两个槽，签名的发布，新版本三次起不来就退回。

## 怎么做到的

- 内核是主线 7.3，不用厂商的 2.6.31。主线没有的电子纸驱动和电源键做成了补丁。
- 新内核经 kexec 从出厂系统里起来。新系统的文件放在用户盘上。
- app 是 WebAssembly。32 位 ARM 上由 wasmtime 的 Pulley 解释着跑。
- 整个系统用 48 MB 左右的内存。

## 照着做

动手以前先备份整个 eMMC。步骤按这个顺序读：

1. [docs/jailbreak.md](docs/jailbreak.md)：降级、越狱、连上设备、备份。
2. [docs/hardware.md](docs/hardware.md)：芯片和分区。
3. [docs/waveform.md](docs/waveform.md)、[docs/wifi.md](docs/wifi.md)：波形文件和 Wi‑Fi 固件。两样都从你自己的设备上取，仓库里没有。
4. [docs/boot.md](docs/boot.md)：出根文件系统，把 VibePaper 起到 Kindle 上。
5. [docs/ota.md](docs/ota.md)：在线升级。

内核的全部源码在 [kernel/](kernel/)：六个补丁、设备树、配置、出 `boot.img` 的脚本。波形文件和 Wi‑Fi 固件编在 `boot.img` 里，所以每台设备出自己的一份。

根文件系统里的 QingOS 还没有公开，现在不能只用这个仓库从源码出它。

app 用 Rust 写，编成 WebAssembly。写 app 用的 SDK 是公开的：[second-state/qingos-sdk](https://github.com/second-state/qingos-sdk)。

两个 app 的说明：[docs/weread.md](docs/weread.md)、[docs/reader.md](docs/reader.md)。界面的说明：[docs/ui.md](docs/ui.md)。

## 要知道的事

- 现在只支持 Kindle Paperwhite 第一代（机身 `EY21`）。别的型号欢迎提 issue。
- 微信读书没有公开的接口。这个 app 走网页版的接口，只适合读自己账号里的书。
- 越狱和换系统的风险由你自己承担。

## 目录

- `apps/weread/`、`apps/reader/`：两个 app。`crates/pagetext/`：共用的取段和分页。
- `kernel/`：内核补丁、设备树、引导。`machine/`：机型。`product/`：产品配置、出镜像和在电脑上跑的脚本。
- `web/`：在浏览器里安装的网页。还没在真机上走过，没有发布。
- `docs/`：文档。文档现在是中文的。

开发的现状在 [AGENTS.md](AGENTS.md)。

## 许可证

MIT，见 [LICENSE](LICENSE)。`kernel/` 里对 Linux 内核的改动按 GPL-2.0。
