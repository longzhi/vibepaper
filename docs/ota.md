# 在线升级

VibePaper 用 QingOS 的在线升级。机制和 VibePlay 一样：两个槽、签过名的发布清单、起不来自己退回。整套机制写在 qingos 的 docs/adr/0060。
2026-11-28 在真机上验过：0.1.0 升到 0.1.1；再装一个故意坏掉的 0.1.2，三次起不来以后退回 0.1.1。

## 设备上是什么样

Kindle 没有我们自己的引导程序。选槽的是出厂系统里的一段脚本（板子 `kindlepw1` 的 `kexec/boot.sh`）。
文件都在用户盘的 `vp/` 下，不写出厂的分区：

| 文件 | 是什么 |
|---|---|
| `vp/a/`、`vp/b/` | 两个槽。每个槽里是 `boot.img`（内核、设备树、第一段引导）和 `rootfs.cpio.gz`（系统） |
| `vp/boot.env` | 先试哪个槽、每个槽还剩几次。文字的：`BOOT_ORDER`、`BOOT_a_LEFT`、`BOOT_b_LEFT` |
| `vp/boot.sh` | 选槽的脚本。每次给选中的槽减一次，再用 kexec 跳进去 |
| `vp/state.img` | 状态盘。升级不动它：登录、设置、书的进度都留着 |

一次升级的经过：

1. 设备取 `<url>/kindlepw1/<通道>.json` 和它的签名。签名用镜像里的公钥验（`product/update-keys/`）。
2. 版本比自己新：下载清单里的文件，校验，写进不在用的那个槽。
3. 把 `boot.env` 改成先试新槽，给它三次。
4. 重启。`boot.sh` 起新槽。系统跑满 20 秒，qinit 把次数改回三。
5. 新槽起不来：看门狗让 Kindle 回到出厂系统。三次都起不来，`boot.sh` 起旧槽。

## 怎么发一版

```sh
# 1. 改版本号：product/qing.toml 的 [update] version
# 2. 出根文件系统（内核有改动时，先出板子的 boot.img 放到 out/kindlepw1/）
product/pack-kindle.sh
# 3. 出发布，写到 out/releases/
product/release.sh
```

私钥在仓库外：`~/.config/qing/vibepaper-ota.key`。丢了就发不了设备认的版本，要备份。

## 设备怎么查、怎么装

- 屏上：设置 → 系统。有新版时那一行会写。
- 控制台：`GET /api/update` 只查，`POST /api/update` 查到新的就装。装完要重启。
- 联上网以后设备自己每天查一次。

## 现在的限制

- **发布还传不上去。** `[update] url` 是 `https://updates.korekore.ai/vibepaper`（11-29 改的，和 VibePlay 同一个主机，路径是产品名）。
  VibePlay 的 `product/release.sh` 把发布传到 R2 的桶 `korekore-updates`（令牌在 `~/.config/qing/r2-updates.env`）。
  这个仓库的 `product/release.sh` 只写到 `out/releases/`，还没有往上传的那一步：加上以前，设备查升级查不到。
- **开发时的那条路停了。** 11-28 验升级时 `url` 是 `http://qing.update`，由借网的代理 `product/tether.py` 从 `out/releases/` 给。
  代理里那段还在；要再走这条路，出镜像时把 `url` 临时改回 `http://qing.update`。
- 没有 Wi‑Fi 时设备经借网的代理出去，https 的地址也走得通（微信读书就是这样连的）。
- **重启以后要有人从出厂系统里起它。** Kindle 开机进的是出厂系统。现在由 Mac 跑 `product/kindle-boot.sh`（它调设备上的 `boot.sh`）。
  做了「开机自己进 VibePaper」以后，让那个钩子调 `vp/boot.sh` 就行，退回的逻辑已经在里面。
- 下载的文件先放在内存里（30 MB 左右），全对了才写槽。
- `product/kindle-boot.sh --files` 把本机的这一版放进槽 a，并把顺序改回先试 a。
