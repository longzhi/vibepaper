# VibePaper 的界面

2026-11-29 重做。规矩是 qingos 的 ADR 0061（GUI 的概念）。样子照设计稿「VibePaper 的界面」，15 张屏。

## 每一屏归谁

系统、产品、app 各管各的。改一屏以前先看它归谁。

| 设计稿的屏 | 归谁 | 在哪 |
|---|---|---|
| 状态栏（钟、无线、电量） | 系统画。家上画不画、能不能点归产品 | qingos `view/pages.rs`；`[screen] status_bar`、`status_tap` |
| 页头（回、页的名字、回家） | 系统画 | qingos `view/pages.rs` |
| 家：登录了、还没登录 | 系统的页。摆法归产品，字从 app 钉的卡里取 | `product/home/home.toml`；卡在 `apps/weread` |
| 睡着时 | 系统画。画什么归产品 | `product/home/asleep.toml` |
| 盖在家上的卡 | 系统画。卡是 app 或系统推的 | qingos `view/pages.rs` 的 `card_layer` |
| 登录、书架、阅读页、目录 | app 交内容，系统画 | `apps/weread/src/lib.rs` |
| 点顶上以后（盖上来的系统栏） | 系统画。「目录」是阅读页交给系统的按钮 | qingos `view/pages.rs` 的 `exit_layer` |
| 在等、出错 | app 只报页的状态，系统画 | 同上 |
| 设置、app、集市、连 Wi‑Fi | 系统的页 | qingos `view/syspages.rs` |

## 微信读书的页

四页，各有地址。系统随时来要哪一页，app 就交哪一页。细的在 docs/weread.md。

| 地址 | 页的名字 | 上一层 | 内容 |
|---|---|---|---|
| `weread/login` | 登录微信读书 | 没有 | 图（二维码）、说明、按钮「换一个新码」 |
| `weread/shelf` | 书架 | 没有 | 清单，一格一本 |
| `weread/reader?book=…` | 书名 | 书架 | 长文字。不要系统栏。交给系统：进度、「目录」 |
| `weread/toc?book=…` | 目录 | 阅读页 | 清单，一行一章 |

app 的入口：没登录去 `login`，登录了去 `shelf`。

## 家上的字从哪来

家是系统的页，app 画不到。app 钉两张卡，产品的坐标文件从卡的字段里取字。
- 记号 `now`：接着读的那一本。字段 `title`、`author`、`chapter`、`pct`、`pct_text`、`when`、`go`、`shelf`、`signed_in`、`signed_out`、`has_book`。
- 记号 `recent`：最近的另外几本。字段 `r1_title` 到 `r4_go`。
字段的名字是 app 和产品之间的合同。改名要两边一起改。

## 机型的 `[screen]` 里新加的几项

这几项归产品定。机型写了 `[screen]`，产品配置加不进去，所以现在写在 `machine/*/qing.toml`。

| 项 | 值 | 意思 |
|---|---|---|
| `tabs` | false | 没有入口栏。家上有去 app 和设置的按钮 |
| `exit` | "top" | 系统的出口：点屏最上面的一条 |
| `status_bar`、`status_tap` | true | 家上画状态栏，点了进设置 |
| `idle_home_secs` | 0 | 没人碰屏不回家 |
| `asleep_secs` | 600 | 十分钟没人碰屏就睡着 |
| `default_app` | "weread" | 默认的 app |
| `settings` | 六项 | 设置里列哪几项 |

主题加了直角（`radius = 0`）和几个灰。

## 怎么看

```sh
product/shots.sh      # 开发机上把每一屏画成图，在 out/shots/。几秒钟，不用 QEMU
```

要先在 qingos 那边跑过 `image/get-fonts.sh`。
注意：字体目录里有点阵字（FusionPixel）时，开发机上画出来的细字会用错字体。镜像里只带用到的字体，没有这个问题。

## 怎么出镜像

SDK 的改动在本地分支上，没有合进 main。出镜像要让容器里的 cargo 用本地的 SDK：

1. 在三个仓库的上一层放 `.cargo/config.toml`，写 `[patch."https://github.com/second-state/qingos-sdk"]`，指到本地的 `qingos-sdk`（qingos 的 AGENTS.md「坑」里说的做法）。
2. `QINGOS=<qingos 的那个 worktree> QING_MOUNT="<放 .cargo 的目录> <qingos-sdk 的目录>" product/build.sh`
3. 出完把那份 `.cargo/config.toml` 删掉。它对这一层下面所有的仓库都生效。

SDK 合进 main、qingos 钉到新的提交以后，不用这三步。

## 和设计稿不一样的地方

- 底色是白的，字是黑的。设计稿是 `#f4f4f1` 和 `#111111`。电子纸只有 16 级灰，浅灰的底会有噪点。
- 睡着时写「点一下屏，接着读」。设计稿写的是按电源键。这台设备的电源键还没有驱动。
- 还没登录的家上，右下角的设置按钮带「设置」两个字。设计稿只有图标。
- 设置里「系统和升级」那一行，没有配升级时叫「系统」。
- 集市里的 app 是集市给的。设计稿里的几个是例子。
- 出错的页，大字和说明是 app 写的（「没取到这本书」）。系统只加「再试」。

## 没做的

- 输入框给 app 用（ADR 0061 第 27 条）。微信读书去掉验证码以后没有例子了。
- 层的次序没有改完：问话卡还不是层。这台设备没有麦克风，平时碰不到。
- 「字和版面」只有字号。行距、字体还不能换。
- 电量：内核里电池还没有驱动，状态栏上不画电量。
- 滚动。清单和长文字现在都是翻屏。

## 验到哪了

- 开发机：三个仓库的测试都过。每一屏画成了图，对过设计稿。
- QEMU（2026-11-29，机型 qemu，假的服务端）：点屏走了一遍，都对。
  家（没登录）→ 扫码登录 → 断网时页报出错、点「再试」→ 二维码 → 登录好了 app 自己去书架 → 家上的两张卡更新 →
  开书 → 翻屏 → 点屏顶上叫出系统栏 → 目录 → 换章 → 在章的开头往前翻，到上一章的最后一屏 → 回 → 设置 → Wi‑Fi。
  没走的：集市（没配集市的地址）、睡着（要等十分钟）、盖在页上的卡、连 Wi‑Fi 填口令（QEMU 没有无线网卡）。这几屏只在开发机上画过图。
- Kindle 真机：新的界面没有跑过。要验的：点屏最上面一条手指够不够得着、电子纸翻一屏刷几次、十分钟睡着以后碰屏醒不醒。
- 真的微信读书账号：重写以后没有跑过。
- 长文字现在不两端对齐，右边不齐。

