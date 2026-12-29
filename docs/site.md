# 网页安装

让人在浏览器里给 Kindle 装 VibePaper。网页在仓库 longzhi/vibepaper-site，放在平级的 `../vibepaper-site`。推到它的 `main` 就部署。
这一页写这个仓库管的那一半：给所有人用的安装文件怎么出。

**还没在真机上走过一遍。**

## 为什么一份镜像能给所有人用

波形文件每台不一样，Wi‑Fi 固件不能分发。以前这两样编在 `boot.img` 里。
通用的 `boot.img`（`GENERIC=1 kernel/build.sh`）里没有它们。`kernel/kexec/getfw.sh` 在第一次开机时从出厂系统里取，打成 `vp/fw.cpio`，`kload` 把它当 initrd 交给新内核。
它也看板名和出厂内核：不是 Paperwhite 第一代、不是 5.3.3，就不跳。

## 出一版

```sh
# 1. 通用的 boot.img，在 Linux 容器里。kload 和 kexec-mod.ko 用原来的
GENERIC=1 BUSYBOX=<静态的 armhf busybox> kernel/build.sh <目录>
cp <目录>/boot.img out/kindlepw1/boot-generic.img
# 2. 给别人用的根文件系统：控制台默认关、口令随机、没有 telnet。qingos 停在 product/qingos.toml 的那一版
VP_PUBLIC=1 product/pack-kindle.sh
# 3. 打包到 out/site。不是通用的、开发用的、QingOS 不是 product/qingos.toml 那个标签的，它不出
product/site-images.sh
# 4. 在本机的网页上走一遍：http://localhost:8000/flash/
(cd ../vibepaper-site && node build.mjs --from ../vibepaper/out/site && python3 -m http.server -d dist 8000)
# 5. 传到 R2 的桶 korekore-updates，放在 vibepaper/install/<版本>/，再让网页用它
#    同一个版本不传第二次。别的产品也在这个桶里，只动 vibepaper/
cp out/site/manifest.json ../vibepaper-site/release.json    # 提交，推到那边的 main
```

## 发布以前

在真机上验：

1. 通用的 `boot.img` 起得来，屏和 Wi‑Fi 都对（initrd 这条路只在 QEMU 里验过）。
2. Chrome 认得出 Kindle，序列号是 `B024` 开头。没查到 U 盘模式下 USB 报的就是机身的序列号；不是的话人自己填。
3. macOS 上写完，根目录里没有 `._` 开头的 `.bin`。
4. 插着充电的 USB 线重启，留在出厂系统（`auto.sh` 问 `lipc-get-prop com.lab126.powerd isCharging`）。这是装好以后回原来系统的路，一定要验。
5. 没有 `usbnet/auto` 文件时，开机钩子也会跑。

还有：在线升级的发布（`product/release.sh`）现在带的是开发机那一份 `boot.img`，里面是那一台的波形文件。从网页装的设备不能收它。开始往外发升级以前，发布也要换成通用的。

## 测试

`kernel/kexec/getfw-test.sh` 验 Kindle 上取固件的脚本，对着假的出厂系统。网页和打包脚本一起验：`../vibepaper-site` 里 `npm test`。
