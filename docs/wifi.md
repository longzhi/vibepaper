# Wi‑Fi：AR6003 用主线的 ath6kl，固件用出厂系统里的（2026-11-28）

没在设备上验。这是对着备份和内核源码查的。

## 驱动

- 主线有 `drivers/net/wireless/ath/ath6kl`，SDIO 的那头是 `ath6kl_sdio`。它认 AR6003 的 hw2.0 和 hw2.1.1。
- 内核配置：`CONFIG_CFG80211`、`CONFIG_ATH6KL`、`CONFIG_ATH6KL_SDIO`。它是 fullmac，不要 `CONFIG_MAC80211`。
- 设备树：Wi‑Fi 在 `&esdhc2`，4 位。电源是 gpio5 28（高有效，上电后等 40 毫秒）。照 Kobo Aura 的写法用 `mmc-pwrseq-simple` 或 `regulator-fixed`。
  这些 GPIO 来自厂商源码的调研（`mainline-imx50.md`），没在设备上核对。

## 固件

主线驱动在 `/lib/firmware/ath6k/AR6003/hw2.1.1/` 下找这几个文件。我从备份的系统分区（`/opt/ar6k/target/AR6003/hw2.1.1/bin/`）取出来，
按主线的名字放在 `~/kindle-pw1/wifi-fw/ath6k/AR6003/hw2.1.1/`：

| 主线要的名字 | 出厂系统里的文件 | 大小 |
|---|---|---|
| `athwlan.bin` | `athwlan.bin` | 53,796 |
| `otp.bin` | `otp.bin.yoshime`（`otp.bin` 是指向它的链接） | 3,537 |
| `data.patch.bin` | `data.patch.hw3_0.bin` | 140 |
| `bdata.bin` | `AR6803_diversity_paprd_EVT2_v13_WiFiOnly_internalCap.bin` | 2,048 |

- 这些是 Atheros 的专有固件和这台设备的校准数据，不进仓库。
- `bdata.bin` 是校准数据。出厂系统用链接 `active_calibration` 指向真用的那份；备份里读不出链接指到哪。
  这台是 Wi‑Fi 版，所以我取了名字里带 `WiFiOnly` 的那份。另一份名字里带 `3G`。上设备后用 `ls -l` 核对。
- 补丁的文件名里写着 `hw3_0`。驱动按芯片报的版本号选目录：报的不是 hw2.1.1（0x30000582）时，驱动会说不认识，要看它报的数再定。
- 出厂的脚本 `loadAR6000.sh` 用 `bmiloader` 把 OTP 装到 0x543180、从 0x944c00 执行。主线驱动自己做这些。
- MAC 地址在 idme 里，不在校准数据里。主线驱动没拿到时用校准数据里的，可能是全零或默认值，要用 `ip link set address` 设。

## 用户态

- qingos 的 `crates/qnet/src/wifi.rs` 不带 wpa_supplicant：nl80211 的 CONNECT，四次握手自己在主机上做（收发 0x888E 的帧），再 NEW_KEY、SET_STATION 放行。
- wpa_supplicant 在 ath6kl 上走的也是这条路（CONNECT 加主机握手），所以原理上合得来。
- qingos 的验收只在 `mac80211_hwsim` 上跑过，fullmac 的网卡没试过。真设备上可能有出入，比如 CONNECT 里 ath6kl 不认的属性。

## 真机上掉线（2026-11-29 晚修）

- 现象：连着网一两分钟就断一次，十几秒后自己连回来。
- 日志记下的原因码是 15（四次握手超时，热点断的）。这台路由器连上以后会重新四次握手。
- 以前 qnet 看到重新握手就断开重连。改成就地答完（qingos 1ec068c）以后，热点还是不认第 4 帧：
  新钥匙装得太快，ath6kl 在固件里加密，有时拿新钥匙加密了还没发走的第 4 帧。改成发完第 4 帧等 300 毫秒再装（qingos 35bcd5a）。
- 改完在真机上看到一次重新握手，热点认了，没断。连着 20 多分钟没掉线。
- 断开时日志里有一行 `[wifi] 断开了：原因码 N，热点断的/本机这边断的`（qingos 2ee11b2），以后掉线先看它。
