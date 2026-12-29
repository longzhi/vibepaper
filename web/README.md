# 网页安装

一个静态网页，让人在浏览器里把 VibePaper 装到 Kindle Paperwhite 第一代上，不用命令行。中英两种文字。
要电脑上的 Chrome 或 Edge：网页用 File System Access 写 Kindle 的盘，用 WebUSB 读序列号。

**还没在真机上走过一遍。** 走过以前不要发布（下面「发布以前」）。

## 它做什么

| 步 | 网页做的 | 人做的 |
|---|---|---|
| 1 认型号 | 读 USB 序列号的第 3、4 位。只有 `B024` 能往下走 | 点一下。读不到就自己填前四位 |
| 2 选盘 | 看盘上有没有 `documents`、`system` | 选 Kindle 的盘 |
| 3 固件 5.3.3 | 核对校验和，写升级包 | 下载，按住电源键 |
| 4 到 6 越狱、hotfix、USBNetwork | 核对、解包、写到该放的地方 | 下载，在 Kindle 上点「更新」、输入 `;log mrpi` |
| 7 装 VibePaper | 下载、核对、写进 `vp/`，最后放开机钩子 | 点一下 |
| 8 第一次开机 | 没起来时读 `vp/auto.log`，说原因 | 拔线，重启 |

- 每次插回来都重新看盘，照盘上有什么定到了哪一步。
- 别人的文件（固件、越狱、USBNetwork）不放在网页上。人自己下载，网页照 docs/jailbreak.md 的校验和核对。
- 序列号不存、不发。标签页里只记型号代码。
- 型号查两次。第二次在 Kindle 上：`kernel/kexec/getfw.sh` 看板名和出厂内核，不对就不跳。
- 写到一半断了：`vp/STAY` 还在，Kindle 照旧进原来的系统。

## 为什么一份镜像能给所有人用

波形文件每台不一样，Wi‑Fi 固件不能分发。以前这两样编在 `boot.img` 里。
通用的 `boot.img`（`GENERIC=1 kernel/build.sh`）里没有它们。`getfw.sh` 在第一次开机时从出厂系统里取，打成 `vp/fw.cpio`，`kload` 把它当 initrd 交给新内核。

## 出一版

```sh
# 1. 通用的 boot.img，在 Linux 容器里。kload 和 kexec-mod.ko 用原来的
GENERIC=1 BUSYBOX=<静态的 armhf busybox> kernel/build.sh <目录>
cp <目录>/boot.img out/kindlepw1/boot-generic.img
# 2. 给别人用的根文件系统：控制台默认关、口令随机、没有 telnet。qingos 停在 product/qingos.toml 的那一版
VP_PUBLIC=1 product/pack-kindle.sh
# 3. 打进网页。不是通用的、开发用的，它不出
web/build.sh
# 4. 在本机看
python3 -m http.server -d web/public 8000     # http://localhost:8000
# 5. 部署到 Cloudflare（Workers 的静态文件）
cd web && npx wrangler@4 login && npx wrangler@4 deploy
```

安装文件在 `web/public/images/`，不进仓库，所以要从出镜像的那台电脑上部署，不能让 Cloudflare 直接从 GitHub 出。
没有安装文件时网页也能开，第 7 步会说还没发布。

## 发布以前

在真机上验：

1. 通用的 `boot.img` 起得来，屏和 Wi‑Fi 都对（initrd 这条路没在真机上跑过）。
2. Chrome 认得出 Kindle，序列号是 `B024` 开头。没查到 U 盘模式下 USB 报的就是机身的序列号；不是的话人自己填。
3. macOS 上写完，根目录里没有 `._` 开头的 `.bin`。
4. 插着充电的 USB 线重启，留在出厂系统（`auto.sh` 问 `lipc-get-prop com.lab126.powerd isCharging`）。这是装好以后回原来系统的路，一定要验。
5. 没有 `usbnet/auto` 文件时，开机钩子也会跑。

还有：在线升级的发布（`product/release.sh`）现在带的是开发机那一份 `boot.img`，里面是那一台的波形文件。从网页装的设备不能收它。开始往外发升级以前，发布也要换成通用的。

## 测试

```sh
kernel/kexec/getfw-test.sh                       # Kindle 上取固件的脚本，对着假的出厂系统
D=$(mktemp -d)/fx; web/test/fixtures.py $D && web/build.sh $D/in && node web/test/run.cjs $D
```

第二条在 Chromium 里把八步走一遍，Kindle 的盘用浏览器的 OPFS 代替。它会盖掉 `web/public/images`：测完要重跑 `web/build.sh`。

`public/vendor/xz-decompress.min.js` 是 npm 的 `xz-decompress` 0.2.3，没有改，许可证写在文件开头。
