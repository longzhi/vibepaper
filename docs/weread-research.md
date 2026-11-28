# WeRead (微信读书) for a no-JS, HTTP-only client — research notes

Date: 2026-11-28. Web research only. No account was used. Nothing here was tested with a logged-in session.

Evidence levels used below:

- **[live]** I sent an unauthenticated request today and saw the response.
- **[official-js]** I read Tencent's own public script.
- **[code]** I read the source of a community client (repo and path given).
- **[doc]** A community repo documents it; I did not read matching code.
- **[hearsay]** Issue comments, blogs, search snippets.

## 0. Summary

There are four ways in. All four are in use by maintained projects in 2026.

| Route | Auth | Gives chapter text? | Needs JS engine? | Fit for this client |
|---|---|---|---|---|
| A. Main web JSON + `/web/book/chapter/e_*` shards | web cookies `wr_vid`, `wr_skey`, `wr_rt` | Yes, real Unicode XHTML after decode | No. MD5, SHA-256, base64, one small hash | **Recommended** |
| B. Kindle simplified edition `/wrwebsimplenjlogic/*` | same cookies, Kindle User-Agent | Yes, but text is font-obfuscated | No, but state sits in a JS function expression | Fallback / login |
| C. Official "WeRead Skill" gateway `i.weread.qq.com/api/agent/gateway` | `Authorization: Bearer wrk-...` API key | **No body text.** Shelf, info, catalog, progress read, notes | No | Good for shelf and metadata |
| D. E-ink Android app API `i.weread.qq.com/*` | headers `vid`, `accessToken` from `/login` | Yes via encrypted chapter packages | No, but package decryption is closed (native `.so`) | Not recommended |

Recommended build: log in with the Kindle-edition QR flow or the main web QR flow, keep the cookies, use route A for shelf, catalog, text and progress. Optionally add route C for the shelf if the owner enables the Skill and stores an API key.

## 1. Login

### 1.1 Kindle simplified edition QR flow (verified best)

Source: Tencent's script `https://cdn.weread.qq.com/web/wrwebsimplenjlogic/client/login.dc74cd.js` **[official-js]**, plus
`Lin0u0/TrimUI-WeRead` `src/auth.c`, `src/api.h` **[code]** and `Exhen/wereadlite.koplugin` `wereadlite/kindle/login.lua`, `wereadlite/config.lua` **[code]**.

Base: `https://weread.qq.com/wrwebsimplenjlogic/api`. The official script appends `platform=desktop` to every request.

User-Agent used by both clients (Kindle browser string):
`Mozilla/5.0 (X11; U; Linux armv7l like Android; en-us) AppleWebKit/531.2+ (KHTML, like Gecko) Version/5.0 Safari/533.2+ Kindle/3.0+`

Steps:

1. `GET /wrwebsimplenjlogic/api/getuid?platform=desktop` → `{"uid":"<uuid>"}`. **[live]** returned a UUID today.
2. QR content is the plain URL `https://weread.qq.com/web/confirm?pf=2&uid=<uid>`. The device can draw this QR itself.
   The server can also draw it: `GET /api/qrcode?url=<urlencoded confirm url>` → `{"succ":1,"data":"data:image/png;base64,..."}`.
3. Long poll: `POST /api/getlogininfo` with JSON `{"uid":"<uid>","cgiKey":"<random number string>"}`.
   Headers: `Content-Type: application/json`, `Origin: https://weread.qq.com`, `Referer: https://weread.qq.com/wrwebsimplenjlogic/login`.
   The call can block about 40 s. A timeout means "keep waiting". Response when confirmed has `vid`, `skey`, `code`, `isAutoLogout`. `scan != 0` means scanned. `scan == 0` on an error response means the QR expired.
   `vid` can be a number or a string.
4. `POST /api/weblogin` with JSON `{"vid":<vid>,"skey":"...","code":"...","isAutoLogout":<bool>,"pf":2,"cgiKey":"<same>","fp":"<fingerprint or empty>"}`.
   Success response has `vid`, `accessToken`, `refreshToken` (also `name`). The response also sets cookies.
   wereadlite also writes `wr_vid=<vid>`, `wr_skey=<accessToken>` itself.
5. Session check: `GET /wrwebsimplenjlogic/shelf`. A logged-in session returns the shelf page. A stale one lands on `/wrwebsimplenjlogic/login`.

### 1.2 Main web QR flow (classic)

Source: `88825/wereadx` `src/apis/web/login.ts` **[code]** (fork of champkeh/wereadx), `ylw1997/wereadapi` `tests/weread_api_test.py` and `docs/apis/*.md` **[code]**, `zhaohongxuan` blog 2022 **[hearsay]**.

All are `POST` with JSON to `https://weread.qq.com`:

1. `POST /web/login/getuid` body `{}` → `{"uid":"<uuid>"}`. **[live]** works today.
2. QR content: `https://weread.qq.com/web/confirm?pf=2&uid=<uid>`.
3. `POST /web/login/getinfo` body `{"uid":"<uid>"}`. Long poll. Returns the scan info object (`vid`, `skey`, `code`, `redirect_uri`, `expireMode`, `pf`, ...).
4. `POST /web/login/weblogin` body = the getinfo object with `redirect_uri`, `expireMode`, `pf` removed and `fp:""` added → `{vid, accessToken, refreshToken, ...}`.
5. `POST /web/login/session/init` body `{"vid":<vid>,"pf":0,"skey":"<accessToken>","rt":"<refreshToken>"}` → `{"success":1}` and `Set-Cookie` for `wr_vid`, `wr_skey`, `wr_rt`, `wr_pf`, `wr_ql` (httpOnly).
   `teng-lin/weread-omni` `src/api/web-reader.ts` **[code]** sends `pf:2, ql:false` here and checks `success === 1`.
6. Optional: `GET /web/login/notify`.

`/web/login/session/init` is the bridge: any valid `(vid, accessToken, refreshToken)` triple becomes web cookies. weread-omni uses it with tokens from the e-ink app login.

### 1.3 "Skills page" QR flow (newest, used by finlater and miuread)

Source: `finlater/weread.koplugin` `weread/lib/qr_login.lua`, `scripts/verify_qr_login.py`, `docs/weread-api-reference.md` **[code]**.

1. Create a random 32-bit decimal `wr_fp` cookie. Keep it for the life of the install.
2. `GET https://weread.qq.com/r/weread-skills` (collect any cookies).
3. `GET https://weread.qq.com/api/auth/getLoginUid` → `{"uid":"..."}`. **[live]** works today.
4. QR content: `https://weread.qq.com/web/confirm?uid=<uid>` (no `pf`).
5. Poll `GET /api/auth/getLoginInfo?uid=<uid>&otp=` every 0.5 s, 5 s socket timeout, 300 s total.
   Success: `{"succeed":true,"webLoginVid":"...","accessToken":"...","refreshToken":"..."}`.
   Other states in `logicCode`: `NEED_OTP` (phone shows a 4-digit code; resend with `otp=<code>`), `LOGIN_TIMEOUT`, `OTP_EXPIRED`, `OTP_NOT_MATCH`.
6. Build cookies by hand: `wr_vid=<webLoginVid>`, `wr_skey=<accessToken>`, `wr_rt=<urlencoded refreshToken>`, `wr_ql=0`, plus `wr_fp`.
7. `GET /api/userInfo?userVid=<vid>` with headers `X-Vid`, `X-Skey` and the cookies → `name`.
8. `GET /api/skills/apikeyGet?only_show=1` (same headers) → `{"apikey":"wrk-..."}`. Empty if the owner has not enabled the Skill in the phone app (我 → 设置 → 微信读书 Skill → 获取 API Key).

Known trouble **[hearsay]**: `getLoginInfo` sometimes returns HTTP 401 / `-2013 鉴权失败`; retry or change network (finlater issue #214, miuread issue #136).

### 1.4 Cookies, lifetime, renewal

- Needed: `wr_vid`, `wr_skey`, `wr_rt`. Seen but optional: `wr_name`, `wr_avatar`, `wr_gender`, `wr_pf`, `wr_ql`, `wr_fp`, `wr_gid`, `wr_localvid`.
- `wr_skey` lives 5400 s (90 min). Source: zhaohongxuan blog, 2022 **[hearsay]**. `wr_rt` lifetime: not found; people report weeks to months.
- Renew: `POST https://weread.qq.com/web/login/renewal`
  Body `{"rq":"%2Fweb%2Fbook%2Fread","ql":false}` (`rq` = URL-encoded path of the request that failed).
  Headers: `Content-Type: application/json;charset=UTF-8`, `Origin: https://weread.qq.com`, `Referer: https://weread.qq.com/`, `Cookie`.
  Success `{"succ":1}` plus `Set-Cookie: wr_skey=...` (sometimes `wr_vid`, `wr_rt`). Response headers `x-wr-ticket` and `x-wrpa-0` may appear; finlater saves them for 公众号 requests. **[code]** finlater `weread/lib/client.lua` `renew_cookie`, wereadx `web_login_renewal`.
  Failure bodies: `{"errCode":-12013,...}` (WeChat authorisation expired; scan again), `{"errCode":-2013,"errMsg":"鉴权失败"}`.
- Only store cookies from a renewal after `succ == 1`. Do not keep two `wr_skey` values (host-only and domain); a stale duplicate gives `-2012`.
- Renew when a call returns `-2012` or HTTP 401, or when the stored `wr_skey` is older than about 60 min. finlater limits renew attempts to one per 10 min.
- Multi-device: a second QR login without a distinct `wr_fp` can invalidate the first session (finlater issue #158, fixed by per-install `wr_fp`; their doc records a live comparison on 2026-10-03). So send a stable random `wr_fp` (or `fp` in `weblogin`) from the first request.

Error codes seen across projects: `-2010` user not found / unauthenticated, `-2012` 登录超时, `-2013` 鉴权失败, `-12013` re-login needed, `-2014` 请求频率超限 (HTTP 499), `-202` shelf blocked (HTTP 499, see section 4), `-2041` 公众号 credential rejected.

## 2. Shelf, book info, catalog, progress

### 2.1 Main web endpoints with cookies (route A)

Base `https://weread.qq.com`. Send a desktop browser `User-Agent`, `Referer: https://weread.qq.com/`, and for POST `Origin` and `Content-Type: application/json;charset=UTF-8`.

| Call | Notes | Evidence |
|---|---|---|
| `GET /web/shelf/sync` | Query options `onlyBookid`, `cbcount`. Returns `books[]` (`bookId`, `title`, `author`, `cover`, `readUpdateTime`, `finishReading`, ...), `bookProgress[]`, `archive[]` | [code] ylw1997 test client; long used by obsidian-weread-plugin era tools |
| `POST /web/shelf/syncBook` | body `{"bookIds":[...]}` | [code] ylw1997 |
| `GET /web/shelf/bookIds?bookIds=a,b` | | [doc] |
| `GET /web/book/info?bookId=` | | [doc] |
| `POST /web/book/chapterInfos` | body `{"bookIds":["<id>"]}`. Response `data[0]` (or top level) has `bookId`, `format`, `synckey`, `updated[]` with `chapterUid`, `chapterIdx`, `title`, `wordCount`, `level`, `price`, `paid`, `tar` | [code] finlater `fetch_weread_epub.py`, `content.lua` |
| `GET /web/book/getProgress?bookId=<id>&_=<ms>` | Returns `book.chapterUid`, `book.chapterIdx`, `book.chapterOffset`, `book.progress` (0–100), `book.summary`, `book.updateTime` | [code] finlater `client.lua` `get_web_progress` |
| `POST /web/book/read` | Progress and reading-time report, see 2.3 | [code] |
| `GET /api/user/notebook` | Used by obsidian-weread-plugin (current `src/api.ts`) to test cookie validity | [code] |
| `GET /web/book/bookmarklist`, `/web/book/underlines`, `/web/review/list`, `POST /web/book/readReviews`, `GET /web/review/single` | notes; not needed for a reader | [doc]/[code] |
| `GET /web/mp/articles?bookId=MP_WXS_...&offset=`, `GET /web/mp/content?reviewId=` | 公众号; triggers risk control more often | [code] finlater |

`i.weread.qq.com/shelf/sync`, `i.weread.qq.com/user/notebooks`, `i.weread.qq.com/book/info` with web cookies: older tools (weread2notion and similar) used them. Current obsidian-weread-plugin uses `weread.qq.com` only. I did not confirm they still accept cookies. **[hearsay]**

### 2.2 Official Skill gateway (route C)

Source: finlater `docs/weread-api-reference.md`, `client.lua` `gateway()` **[code]**; press coverage of the May 2026 launch **[hearsay]**.

`POST https://i.weread.qq.com/api/agent/gateway`
Headers `Authorization: Bearer wrk-...`, `Content-Type: application/json`. No cookies.
Body: `{"api_name":"/shelf/sync","skill_version":"1.0.5", ...params at top level}`. `{"api_name":"/_list"}` lists the available calls.

Useful calls: `/shelf/sync` (`books[]`, `albums[]`, `mp`, `archive[]`), `/book/info`, `/book/chapterinfo` (`chapters[]` with `chapterUid`, `chapterIdx`, `title`, `wordCount`, `level`), `/book/getprogress` (`book.chapterUid`, `book.chapterOffset`, `book.progress`, `book.updateTime`), `/store/search`, `/user/notebooks`, `/book/bookmarklist`, `/readdata/detail`.
It gives **no chapter text** and has no progress write. If the response has `upgrade_info`, the skill version is too old.

### 2.3 Progress and reading-time report on main web

Source: finlater `weread/lib/protocol.lua` (`make_enter_read_payload`, `make_read_payload`, `web_app_id`), `docs/weread-api-reference.md` §3.5 **[code]**; ylw1997 `read-init` / `read` **[code]**.

`POST https://weread.qq.com/web/book/read`, `Referer` = the reader URL.

First call when a book opens ("read-init", no time fields):

```json
{"appId":"wb...h...","b":"e(bookId)","c":"e(chapterUid)","ci":<chapterIdx>,"co":<chapterOffset>,
 "sm":"<first ~20 chars at the position>","pr":<0-100>,"ct":<unix s>,"ps":"<psvts>","pc":"<pclts or e(ct)>","s":"<sign>"}
```

Later calls add `"rt":<seconds since last report>,"ts":<unix ms>,"rn":<0-999>,"sg":"<sha256 hex of str(ts)+str(rn)+token>"`.

- `token` = `reader.token` from the reader page state. finlater falls back to the constant `3c5c8717f3daf09iop3423zafeqoi`.
- `s` = `sign(sorted_query(all fields except s))`, see 3.2.
- `appId`: `prefix` = for the first 12 space-separated parts of the User-Agent, `len(part) % 10`, concatenated; `hash = 0; for each char: hash = (131*hash + code) & 0x7fffffff`; `appId = "wb" + prefix + "h" + hash`.
- Interval: finlater default 30 s, minimum 10 s, option 60 s.

## 3. Chapter content

### 3.1 Reader page state (needed for `psvts`, `token`)

`GET https://weread.qq.com/web/reader/{e(bookId)}` or `.../{e(bookId)}k{e(chapterUid)}` with a desktop User-Agent and cookies.
The HTML has `window.__INITIAL_STATE__={...};(function` — plain JSON, so a string search is enough.
Fields: `reader.bookInfo.bookId|title|author|format`, `reader.psvts`, `reader.pclts`, `reader.token`, `reader.currentChapter`, `reader.progress`.
weread-omni just does a regex for `"psvts":("..."|\d+)`. **[code]** finlater `fetch_weread_epub.py` `extract_initial_state`, omni `web-reader.ts`.
finlater fetches the chapter's reader page again before each chapter to get a fresh `psvts`.

Note: with a Kindle User-Agent the server collapses `/web/reader/...` back to the simplified edition (TrimUI notes). Use a desktop User-Agent for route A.

### 3.2 Algorithms (pseudo code)

`e(value)` — the id hash used in reader URLs and in `b`, `c`, `pc`:

```
s = string(value); h = md5_hex(s)
out = h[0..3]
if s is all digits: chunks = [hex(int(part)) for each 9-digit slice of s]; flag = "3"
else:               chunks = [concat(hex(byte) for each byte of s)];      flag = "4"
out += flag + "2" + h[30..32]
for i, chunk in chunks: out += hex2(len(chunk)) + chunk; if not last: out += "g"
if len(out) < 20: out += h[0 .. 20-len(out)]
out += md5_hex(out)[0..3]
```

Test vectors (finlater doc): `e("43208843") = c9c321c07293508bc9c79df`, `e("2") = c81322c012c81e728d9d180`, `e("119") = 07e323f027707e1cd7dc674`.

`sorted_query(params)`: sort keys, join `key=encodeURIComponent(value)` with `&`. Booleans print as `false`/`true`. Skip key `s`.

`sign(q)` (the web bundle's `_0x4333f2`):

```
a = b = 0x15051505; n = len(q)
for i = n-1; i > 0; i -= 2:
    a = 0x7fffffff & (a ^ (code(q[i])   << ((n - i) % 30)))   # 32-bit shift, like JS
    b = 0x7fffffff & (b ^ (code(q[i-1]) << (i % 30)))
return lowercase_hex(a + b)
```

In Rust use `u32` with `wrapping_shl`, then sum as `u64`.

### 3.3 Shard requests

`POST https://weread.qq.com/web/book/chapter/e_0`, `e_1`, `e_3` (XHTML parts), `e_2` (CSS, needs `st:1`). TXT-format books (web novels): `t_0`, `t_1`.

Body:

```json
{"b":"e(bookId)","c":"e(chapterUid)","r":<(random 0..9999)^2>,"st":0,"ct":<unix s>,
 "ps":"<psvts>","pc":"e(ct)","sc":1,"prevChapter":false,"s":"<sign>"}
```

Facts from finlater docs and code **[code]**:

- `sc:1` gives the full chapter. `sc:0` can give a short preview that ends in `...`.
- `pc` must be `e(ct)` and must differ from `ps`; if equal, add 1 to `ct`. Otherwise the reply is `{}`.
- Format probe: call `e_0`. A reply that starts with `{` and contains `"bookId"` means TXT format; switch to `t_0`/`t_1`. A reply that starts with 32 hex characters is EPUB format.
- `{}` means wrong signature, stale session, no entitlement, or wrong `sc`/`st`.
- weread-omni sends an extra header `x-wrpa-0: 2097d7b063d6f8b5` on POST and omits `sc`/`prevChapter` for its own uploaded books (`CB_` ids).
- A plain-text client can skip `e_2` and the `tar` image packages (`GET https://res.weread.qq.com/wrco/tar_<bookId>_<chapterUid>`).

So one chapter costs 1 reader page GET plus 3 POSTs (EPUB) or 2 POSTs (TXT).

### 3.4 Shard decode

Each shard = 32 upper-case hex characters (MD5 of the rest) + encoded body. Check the MD5, strip it, concatenate `e_0 + e_1 + e_3` (or `t_0 + t_1`), then:

```
v = joined[1..]                       # drop the first character
n = len(v)
if n < 4: swaps = []
elif n < 11: swaps = [0, 2]
else:
    k = min(4, ceil(n / 10))
    seed = ""
    for i = n-1 down to n-k:          # last k characters
        seed += decimal(parse_int(binary_string(code(v[i])), base 4))
    m = n - k - 2; w = len(decimal(m)); swaps = []
    for i = 0; len(swaps) < 10 and i + w < len(seed); i += w:
        swaps.push(int(seed[i .. i+w]) % m)
        swaps.push(int(seed[i+1 .. i+1+w]) % m)
for i = len(swaps)-1 down to 1 step 2:
    for shift in [1, 0]:
        swap(v[swaps[i] + shift], v[swaps[i-1] + shift])
bytes = base64_decode(v with '-'→'+', '_'→'/', padding added)
text = utf8(bytes)
```

Result: XHTML (`<html>…<body>…`) for EPUB books, or plain text with `\r\n` and full-width-space indents for TXT books. Text is normal Unicode; no font mapping on this route.
Three independent implementations agree: finlater `scripts/fetch_weread_epub.py` (`swap_positions`, `reverse_swaps`, `decode_encoded_payload`), weread-omni `src/api/web-reader.ts` (`decodeChapterParts`), wereadlite `wereadlite/kindle/codec.lua` (`positions`, `unswap`, `Codec.decode_parts`).

### 3.5 Route B: Kindle simplified edition

Source: `Lin0u0/TrimUI-WeRead` `AGENT.md`, `src/*.c` **[code]**; `Exhen/wereadlite.koplugin` `wereadlite/kindle/*.lua` **[code]**.

- `https://r.qq.com/` → `https://weread.qq.com/` → with a Kindle User-Agent → `/wrwebsimplenjlogic/shelf`.
- Pages: `/wrwebsimplenjlogic/login`, `/shelf`, `/reader?bc=<param>&fs=<font size>` (also `&sect=<n>`, `&anch=`, `&prev=1`), `/mpdetail?reviewId=<id>&fs=`, `/buyreader`.
- XHR (all get `platform=desktop` appended): `GET /api/getuid`, `GET /api/qrcode?url=`, `POST /api/getlogininfo`, `POST /api/weblogin`, `GET /api/logout`, `GET /api/shelfloadmore?idx=<n>&kkIdx=<n>` (→ `books[]`, `bookReaderUrls[]`), `GET /api/reviewId`, `GET /api/catalogloadmore?type=&bookId=&rangeStart=&rangeEnd=` (→ `chapterInfos[]`, `readerUrlParmas[]` — that spelling), `POST /api/bookread`, `POST /api/addbookmark`, `POST /api/removebookmark`, `POST /api/kvlog`, `POST /api/clog`.
- Pages are server-rendered. State is in `window.__NUXT__=(function(a,b,...){return {...}})(args)`. It is a JS function expression with parameter aliases, not JSON. Both clients wrote a small alias resolver instead of a JS engine. Large books have over 2000 aliases.
  Shelf: `state.shelf.books`, `bookReaderUrls[*].param` maps `bookId` → `bc`.
  Reader: `reader.bookInfo`, `reader.curChapter`, `reader.curChapterUrlParam`, `prevChapterUrlParam`, `nextChapterUrlParam`, `chapterSections`, `curChapterSection`, `reader.progress.book.*`, `reader.token`, `firstPageCatalogs`/`lastPageCatalogs` (`indexes[]`, `readerUrlParams[]`).
- Body text is in the HTML: `<div id="readerContent">` (or `readerContentRenderContainer`), one `<span wco="N">` per character (`wco` = character offset). wereadlite also handles the case where the div holds a shard string in the 3.4 encoding.
- **The text is font-obfuscated.** The page draws it with `https://cdn.weread.qq.com/app/assets/test-font/fzys_reversed.ttf` ([live]: HTTP 200, `Last-Modified` 2023-10-28). The codepoints in the HTML are not the visible characters.
  TrimUI renders with that exact font (its issue #1 "Garbled text" is this). wereadlite ships a 83 KB table `fzys_map.bin` (`WRMP` header, big-endian u16 `from`,`to` pairs) built by glyph-outline matching against the normal 方正悠宋 font, and remaps CJK codepoints.
- Large chapters are split into sections; load more with `&sect=<n>`. A page is 15–70 KB or more.
- Progress: `POST /wrwebsimplenjlogic/api/bookread` body
  `{"b":"<bookId>","c":<chapterUid>,"ci":<chapterIdx>,"co":<char offset>,"sm":"<~20 chars>","pr":<0-100>,"rt":<seconds>,"ts":<ms>,"rn":<0-999>,"tk":"<reader.token>","ct":<s>}`.
  No `s` signature and no hashed ids. Success `{"data":{"succ":1},"isTimeValid":1}`. First report `rt=0`, then about every 30 s, pause after about 120 s idle. A `sessionTimeout` reply means log in again.

Route B needs no MD5/hash work for progress, and its traffic is what Tencent expects from a Kindle. Its costs are the `__NUXT__` parser and the font. If the device can render a TTF, drawing with `fzys_reversed.ttf` avoids the mapping table, but then the app never holds real text (no search, wrong `sm` unless the obfuscated string is echoed back, which is what the official page does).

### 3.6 Route D: e-ink app API

Source: `teng-lin/weread-omni` `docs/endpoints.md` (catalog of 184 endpoints from the WeRead E-Ink 2.1.2 APK), `src/auth/qrlogin.ts`, `src/auth/token.ts`, `src/profile.ts` **[code]**.

- Login: `GET https://i.weread.qq.com/wxticket?nonceStr=weread` → `{signature,timeStamp}`;
  `GET https://open.weixin.qq.com/connect/sdk/qrconnect?appid=wxab9b71ad2b90ff34&noncestr=weread&timestamp=..&scope=snsapi_userinfo,snsapi_timeline,snsapi_friend&signature=..` → `uuid`;
  QR content `https://open.weixin.qq.com/connect/confirm?uuid=<uuid>`;
  long poll `GET https://long.open.weixin.qq.com/connect/l/qrconnect?f=json&uuid=..[&last=..]` → `wx_errcode` 408 wait, 404 scanned, 405 confirmed with `wx_code`, 402 expired, 403 declined;
  `POST https://i.weread.qq.com/login` with `{code, deviceId, deviceName, deviceType:3, installId, isFromQrcode:1, random, timestamp, signature: sha256(timestamp+deviceId+random), ...}` → `{vid, accessToken, refreshToken}`.
- Refresh: `POST /login` with `refreshToken` and the same signature shape.
- Auth headers on every call: `vid: <vid>`, `accessToken: <token>`, plus app version headers.
- This is a different login from the web one. A web cookie is not a mobile credential (REweread doc says the same). The other direction works: mobile tokens → `/web/login/session/init` → web cookies.
- Text comes from `/book/chapterdownload` as encrypted packages. miuread decrypts them with a closed native library (`libs/*/libmiucodec.so`). No open decoder found. Not usable from WASM without reverse engineering.

### 3.7 What works in 2025–2026

- Route A: finlater/weread.koplugin (1126 stars, pushed 2026-11-18, v1.7.1) and miuread (pushed 2026-11-27) use `e_0/e_1/e_3` and `t_0/t_1` as the text path today. weread-omni (pushed 2026-11-16) uses the same decode. REweread (reMarkable Move, 2026-10) uses the same route.
- Route B: wereadlite (pushed 2026-10-24, v0.2.6) and TrimUI-WeRead (v0.1.12, 2026-05).
- Canvas: the desktop web reader has drawn pages on `<canvas>` since about 2023, so DOM scrapers (WeReadScan, weread-exporter style Selenium/Chrome tools) had to hook the canvas or screenshot pages. The shard endpoints behind the canvas still return decodable XHTML; that is the path above. A V2EX thread (2025-02) confirms users see the web text as encrypted. **[hearsay]** for the dates.
- The obfuscated function names in Tencent's bundle (`_0x...`) and the shard path names change with builds. finlater's doc warns the front-end algorithms may change. Keep `e()`, `sign()`, decode and the endpoint list in one small module.
- Older repos named in the task (arry-lee/wereader, malinkang/weread2notion, drunkdream/weread-exporter, WeReadScan, wereader-cli, calibre plugins) were not read. They cover notes export or browser automation, not a no-JS text path.

## 4. Rate limits and account risk

- `-2014 请求频率超限，请稍后再试` with HTTP 499 on the gateway after a burst of `/book/readreviews` calls (finlater issue #134).
- `-202` with HTTP 499 on `/shelf/sync` only, for one account, after bulk downloads. Lasted days. Resetting the API key and scanning again did not clear it; the reporter concluded the block is per account (finlater issue #78, miuread issue #7). miuread then observed a 300 s wait and stops all requests on a rate-limit reply.
- `-2041` on 公众号 articles after heavy use; the official web then showed an image captcha. Reported fix: remove all logged-in devices in the phone app and scan again (finlater issue #62).
- All of these projects carry a disclaimer that an account ban is possible. I found no confirmed report of a permanent ban from normal reading.
- finlater's own guidance: fetch chapters on demand, cache them, do not offer bulk export by default.

Polite use for this client:

- One chapter at a time, on open. At most prefetch the next chapter. Cache decoded text on the device and never refetch a cached chapter.
- Shelf: fetch on entry and on manual refresh only. Cache it.
- Progress: one init report on open, then one report per 30–60 s only while pages turn; stop after about 2 min idle. Report real elapsed time. Do not send reading time when nobody reads.
- Renew `wr_skey` only when needed (older than about 60 min or after `-2012`/401), at most once per 10 min.
- On `-2014`, HTTP 429/499, or `{}` twice in a row: stop, show a message, wait at least 5 min. Do not retry on another route.
- Use one stable User-Agent and one stable `wr_fp` per install. Keep requests serial.
- Only read what the account can read. Paid or member-only chapters return a preview or `{}`.

## 5. Other people on Kindles and e-ink devices

- `finlater/weread.koplugin` — KOReader plugin, AGPL-3.0. Kindle, Kobo and others. Issue #158 was filed from a **Kindle PW1 (firmware 5.6.1)**, so the KOReader route runs on this hardware class. Has a closed-source sibling "wereader".
- `miumiupy98-art/miuread-koreader` (觅阅 MiuRead) — fork of finlater v0.1.1, Kindle-focused, web route plus e-ink app route with a closed native codec.
- `Exhen/wereadlite.koplugin` — KOReader "青春版". Imitates the Kindle web edition, online only, no cache. Uses the Skill gateway for search and stats.
- `Lin0u0/TrimUI-WeRead` — native C + SDL + libcurl client for a TrimUI handheld. Kindle simplified edition only. Closest in shape to this project (small device, no browser). Its `AGENT.md` is the best public description of route B.
- `nasonliu/REweread` — reMarkable Paper Pro Move, built on finlater's Lua modules.
- `teng-lin/weread-omni` — Node SDK/CLI, MIT. Best catalog of the e-ink app API.
- `ylw1997/wereadapi`, `88825/wereadx` — main web endpoint lists and the classic login.
- Kindle browser: the stock experimental browser can open `r.qq.com` / `weread.qq.com` and gets the simplified edition directly; that is the service route B imitates.
- Official alternatives exist only for Android e-ink devices (WeRead 墨水屏版 APK, Android 4.4+).

## 6. Recommended approach for the Rust/WASM client

1. **Login**: Kindle-edition flow (1.1). It is confirmed in Tencent's own script and needs only GET/POST JSON. Draw the QR on the device from `https://weread.qq.com/web/confirm?pf=2&uid=<uid>`. Send a stable random `fp`. Save `Set-Cookie` values; if `wr_rt` is missing, call `/web/login/session/init` with the returned `vid`, `accessToken`, `refreshToken`. Fallback: main web flow (1.2).
2. **Session**: store `wr_vid`, `wr_skey`, `wr_rt`, `wr_fp` on the state disk, never in logs. Renew with `/web/login/renewal`.
3. **Shelf**: `GET /web/shelf/sync` with a desktop User-Agent. Optional: gateway `/shelf/sync` with an API key.
4. **Open a book**: `POST /web/book/chapterInfos`, `GET /web/book/getProgress`, `GET /web/reader/{e(bookId)}k{e(chapterUid)}` for `psvts`, `pclts`, `token`.
5. **Text**: `e_0`, `e_1`, `e_3` (or `t_0`, `t_1`) with `sc:1`; decode (3.4); strip tags to paragraphs; cache per `bookId/chapterUid`.
6. **Progress**: `POST /web/book/read` (2.3). `co` is the chapter character offset; `pr` is whole-book percent.
7. Crates needed: MD5, SHA-256, base64, JSON, a QR encoder. No JS, no canvas, no HTML parser beyond tag stripping.

Open points to check with a real account before coding much:

- Does `weblogin` on the Kindle path set `wr_rt`, or is `session/init` needed? (wereadlite only sets `wr_vid` and `wr_skey` by hand.)
- Do cookies from the Kindle login work on `/web/*` with a desktop User-Agent? finlater proves the token triple is generic, but mixing User-Agents inside one session is untested. If it matters, use flow 1.2 so login and reading share one User-Agent.
- Exact shape of `/web/shelf/sync` today, and the unit of `co` expected by `/web/book/read` for EPUB-format books.
- Whether `token` in `sg` must be the page's `reader.token` or the constant fallback is accepted.

## Sources

- https://github.com/finlater/weread.koplugin — `docs/weread-api-reference.md`, `docs/weread-content-research.md`, `weread/lib/protocol.lua`, `weread/lib/qr_login.lua`, `weread/lib/client.lua`, `weread/lib/read_report.lua`, `scripts/fetch_weread_epub.py`, `scripts/verify_qr_login.py`, issues #62 #78 #134 #158 #214
- https://github.com/miumiupy98-art/miuread-koreader — `README.md`, issue #7
- https://github.com/Exhen/wereadlite.koplugin — `wereadlite/config.lua`, `wereadlite/kindle/login.lua`, `codec.lua`, `reader.lua`, `shelf.lua`, `heartbeat.lua`
- https://github.com/Lin0u0/TrimUI-WeRead — `AGENT.md`, `src/api.h`, `src/auth.c`, `src/reader_font.c`, issue #1
- https://github.com/teng-lin/weread-omni — `docs/endpoints.md`, `src/api/web-reader.ts`, `src/auth/qrlogin.ts`, `src/auth/token.ts`, `src/profile.ts`
- https://github.com/nasonliu/REweread — `docs/weread-web-flow.md`
- https://github.com/ylw1997/wereadapi — `docs/apis/*.md`, `tests/weread_api_test.py`
- https://github.com/88825/wereadx — `src/apis/web/login.ts`
- https://github.com/zhaohongxuan/obsidian-weread-plugin — `src/api.ts`; blog source `zhaohongxuan.github.io/source/_posts/2022-05-16-how-to-relong-cookies-in-weread.md`
- https://cdn.weread.qq.com/web/wrwebsimplenjlogic/client/login.dc74cd.js (Tencent, read 2026-11-28)
- https://cdn.weread.qq.com/app/assets/test-font/fzys_reversed.ttf (HEAD only)
- https://www.v2ex.com/t/1108785 (web text encryption complaint, 2025-02)
- https://www.huxiu.com/article/4859863.html (WeRead Skill launch, 2026-05)
