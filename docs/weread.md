# 微信读书 app

app 在 `apps/weread/`。它用 Rust 写，编成 wasm。在 32 位 ARM 上由 Pulley 解释着跑。
腾讯没有公开的接口。app 走网页版（weread.qq.com）的接口，只给 dragon 自己的账号用。
接口的出处和别人的做法在 [weread-research.md](weread-research.md)（英文，2026-11-28 查的）。

## 它做什么

- 登录：屏上出二维码，用微信扫，在手机上点确认。手机上要验证码时，在屏上输四位数。
- 书架：最近读的在前。点一本就打开。
- 阅读：一页一页翻，到章尾自动换章。有目录。
- 进度：翻页时报回微信读书，最少隔 30 秒报一次。打开书时跟上别的设备的进度。
- 断网：读过的章存在设备上（最多 40 章），重启后不联网也能接着读。

## 代码怎么分

| 文件 | 管什么 |
|---|---|
| `src/proto.rs` | 跟着腾讯前端走的算法：编号的散列 `e()`、签名 `sign()`、正文的解码、XHTML 取字、分页 |
| `src/net.rs` | 联网。要读响应头（Set-Cookie），所以直接用运行时的导入函数，不用 `host::http` |
| `src/qr.rs` | 二维码画成一位黑白的 PNG |
| `src/lib.rs` | 状态、登录、书架、阅读、页、三个能力 |
| `src/tests.rs` | 整条路的测试，服务端是假的 |

腾讯改前端时，多半只要改 `proto.rs`。

## 界面

- app 只交一页，ref 是 `main`。换内容就整页再交一次。
- 家上有一个大按钮「微信读书」，点了开这一页（`app.toml` 的 `[layout]`）。
- 二维码是一张带按钮的图卡，系统把它盖在页上。
- 字号归系统，app 量不了屏。所以「排版」页让人调一行几个字、一页几行。默认是 17 个字、15 行，照 758×1024 估的。

## 要 qingos 的两处改动

都在 qingos 的分支 `claude/kindle-handoff-research-574151` 上（提交 e989d35）。出镜像时 `QINGOS=` 要指到有这个提交的 qingos，不然二维码看不到：

- `crates/qmcp/src/wasm.rs`：替 app 联网的回复里带上响应头 `headers`。续期登录时，新的 cookie 只在 Set-Cookie 里。
- `crates/qscreen/src/view.rs`：盖在页上的大卡是图卡时，把图画出来。原来只画标题和说明，二维码看不到。

## 怎么验

```sh
cargo test -p weread                                  # 服务端是假的
cargo build --release --target wasm32-unknown-unknown -p weread
```

看排版（按 Kindle 的屏画成图）：

```sh
WEREAD_DUMP=/tmp/shots cargo test -p weread dump_pages_for_layout_check
cd ../qingos
QING_PAGE=/tmp/shots/5-reader.json QING_SHOTS=/tmp/shots QING_PAGE_NAME=5-reader cargo test -p qscreen app_page_from_file_renders
```

要先有字体：qingos 的 `image/get-fonts.sh`。

## 在 Mac 上试（不用 Kindle）

```sh
product/build.sh          # 出 armv7 的镜像，要 Docker。第一次十几分钟
product/run.sh fake       # 开窗口，连假的服务端：登录、书架、读书、翻页都能点
product/run.sh            # 开窗口，连真的微信读书：用手机扫窗口里的二维码
```

- 窗口里的屏是 758×1024，和 Kindle 一样。鼠标点就是触摸。
- 假的服务端第三次问就算扫了码。它的三章正文各一万两千字。
- 设置项 `WEREAD_BASE` 是给这个用的：写了就不连微信读书，连它。平时空着。

## 验过的和没验过的

验过：
- `e()` 对三个已知的值。签名、解码、分页、二维码有单元测试。二维码用识别库读回来了。
- 登录、验证码、书架、打开书、翻页、换章、目录、续期、限流、断网接着读：对着假的服务端跑通。
- 真的运行时（开发机）里 app 起得来。点「登录」后，它从微信读书的服务器拿到了登录的编号，推出了二维码。
- 服务端在人没扫时攥着请求不回。运行时 20 秒超时，app 接着问。

- QEMU 的 32 位 ARM 里（app 由 Pulley 解释着跑）：开机 1.4 秒，app 起来用 0.09 秒。
  对着真的服务器，屏上出了二维码，截屏用识别库读得出来。
  对着假的服务端，登录、书架、打开书、翻页、目录都点通了。打开一本书（取目录、进度、一章一万两千字的正文并解码），app 自己算 0.36 秒。
  QEMU 的速度和 Kindle 的不一样，真设备上要再量。

没验过（都要真账号）：
- 扫码以后的事：服务端回的东西对不对，cookie 能不能用。
- 书架和目录的真数据长什么样。
- 章节正文：签名服务端认不认，解码对不对。这是最可能要改的地方。
- 进度上报服务端收不收。
- 在 Kindle 上跑得多快。

## 用的时候注意

- 一次只取一章。不要批量下载：有人因为批量下载，账号的书架接口被停了几天。
- 服务端说请求太勤时，app 停下，告诉人过五分钟再试。它不换一条路重试。
- cookie 存在设备的状态盘上（`/var/qing/data/weread/state.json`），不进日志。
