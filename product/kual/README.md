# 在 Kindle 上点一下就起 VibePaper（KUAL 的扩展）

**没有在真机上验过。** 写这份的时候设备上没有装 KUAL。

平常的做法是从电脑上经 USB 线起（`product/kindle-boot.sh`）。这个扩展让人不接电脑也能起。

1. 在 Kindle 上装 KUAL（NiLuJe 的包，和 USBNetwork 同一个出处）。
2. 把 `vibepaper/` 这个目录拷到用户盘的 `extensions/` 里。
3. 用户盘的 `vp/` 里要已经有 `boot.sh`、`kload`、`kexec-mod.ko`、槽 `a/` 和 `state.img`（docs/boot.md）。
4. 打开 KUAL，点「Start VibePaper」。它跑 `/mnt/us/vp/boot.sh`。

Not verified on a device yet. This KUAL extension runs `/mnt/us/vp/boot.sh`, so you can start VibePaper without a computer.
