# 越狱和备份：Kindle Paperwhite 第一代

dragon 在 2026-10-31 前后越狱，2026-11-28 装上 USBNetwork 并备份。
这一页记做法和踩过的坑。文件放在仓库外：`~/kindle-pw1/files/`。

## 规矩

- Kindle 保持飞行模式。它连上网会自己升级。
- 根目录里不留别的 `.bin`。重启以前清掉。
- 恢复出厂设置会弄坏越狱，要重装。
- 写 eMMC 的任何分区以前，先确认备份在。

## 用到的文件

| 文件 | 来源 | SHA-256 |
|---|---|---|
| `update_kindle_5.3.3.bin` | Amazon 官方 | `bc1a869f0cd9cf33caa75b4b7434c1b08a875bdf1f6fb2692e6323fc0a7453d0` |
| `kindle-jailbreak-1.16.N-r19426.tar.xz` | NiLuJe（MobileRead t=225030） | `7bad4e414fbe1b9a2bc3fd23b4dcb88fa625ddd506942c472efcb114f1428f68` |
| `Update_hotfix_universal.bin` 2.5.0 | GitHub KindleModding/Hotfix | `94d5c05254b70c4905392515411f620168ac238db62c7dcbc48a1e31d5de6c59` |
| `kindle-usbnet-0.22.N-r19297.tar.xz` | NiLuJe | `cf971557d42cc0a6d7699f1c743108c681fa41e3d67ee5802a91932d130d4032` |
| `kual-mrinstaller-1.7.N-r19303.tar.xz` | NiLuJe | `36b3c28a44ad1a91609cc82d2bb9836ad6d7125ba1f63596307bf93f17a9255e` |

## 步骤

1. **降级到 5.3.3**（这台原来是 5.6.1.1，不能直接越狱）。
   - 开飞行模式。把 `update_kindle_5.3.3.bin` 拷到根目录。macOS 上用 `cp -X`。
   - 不推出，不拔线。等 2 分钟，长按电源键约 20 秒。Kindle 重启后装降级包。
   - 坑：先推出或拔线，5.6.x 会删掉降级包。
2. **越狱**。
   - 把 `kindle-5.4-jailbreak.zip` 里面的 7 个文件解到根目录。推出，拔线。
   - 设置 → 菜单 → 更新您的 Kindle。屏底出现 `**** JAILBREAK ****`。
   - 根目录多出 `mkk` 和 `rp`。
3. **装 hotfix**。
   - 把 `Update_hotfix_universal.bin` 放到根目录。拔线，点「更新您的 Kindle」。
   - 根目录多出 `libkh`，书库里多出「Run Hotfix」。
4. **装 MRPI 和 USBNetwork**。
   - NiLuJe 的包只能用 MRPI 装。用「更新您的 Kindle」装，菜单是灰的，包被 Kindle 删掉。
   - 把 MRPI 的压缩包解到根目录，得到 `extensions/MRInstaller` 和 `mrpackages`：
     `COPYFILE_DISABLE=1 tar -xJf kual-mrinstaller-1.7.N-r19303.tar.xz -C /Volumes/Kindle extensions mrpackages`
   - 把 `Update_usbnet_0.22.N_install_touch_pw.bin` 拷进 `mrpackages`。
   - 推出，拔线。在搜索栏输入 `;log mrpi`。Kindle 装完后重启。
   - 不用装 KUAL。`;log` 这条命令是越狱的 `mkk/bridge.sh` 装的。
5. **连上**。
   - 在搜索栏输入 `;un`，再插线。Kindle 不再是 U 盘，Mac 上多一个网口「RNDIS/Ethernet Gadget」。
   - 给这个网口设地址（设备名每次可能不同）：`sudo ifconfig en9 192.168.15.201 netmask 255.255.255.0 up`
   - `ssh root@192.168.15.244`，密码直接回车。要加 `-o HostKeyAlgorithms=+ssh-rsa`。
   - 再输入一次 `;un`，Kindle 变回 U 盘。

## 备份

- ssh 传整盘太慢，每秒 1.4 MB 左右。Kindle 的处理器忙着加密。
- 用 `nc` 直连，每秒 5 MB 左右：
  - Mac：`nc -d -l 9000 > mmcblk0.img`。要 `-d`，不然 macOS 的 `nc` 读到输入结束就关连接。
  - Kindle：`dd if=/dev/mmcblk0 bs=1M | nc 192.168.15.201 9000`
- 备份前让 Kindle 不休眠：`lipc-set-prop com.lab126.powerd preventScreenSaver 1`。重启后这个设置自己复原。
- 备份在 `~/kindle-pw1/backup/`，不进仓库。
- 2026-11-28 的备份：大小 1,967,128,576 字节，和 eMMC 一样。用时 315 秒。
- 核对：在设备上和备份上分别算三段的 SHA-256，三段都一致。三段是分区以前的 32 MB、`mmcblk0p1`、`mmcblk0p2`。
  `mmcblk0p3` 和 `mmcblk0p4` 备份时挂着能写，所以没比。

## 出处

- 降级：MobileRead t=264432。
- 越狱：MobileRead t=186645，管固件 5.0.x 到 5.4.4.2。
- 2013 年的帖子（t=198446）说 5.3.3 装不了。它讲的是另一个包 `kpw_jb.zip`。
- 包只能用 MRPI 装：MobileRead t=225030 第 2 楼。
