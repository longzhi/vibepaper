//! 微信读书：扫码登录，看书架，一页一页读，进度报回去。
//! 腾讯没有公开的接口。这里走网页版的接口，做法和出处在 docs/weread.md。只给自己的账号用。
//!
//! 界面是一页（ref 是 `main`），换内容就整页再交一次。二维码是一张图卡。
//! 状态放在内存里，要留住的存进 `state.json`；章节的正文一章一个文件。

mod net;
mod proto;
mod qr;

use net::Reply;
use qapp::prelude::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

const BASE: &str = "https://weread.qq.com";
const PAGE: &str = "main";
/// 测试用：这个设置项写了，就不连微信读书，连它（假的服务端，tools/fake_server.py）。
const BASE_KEY: &str = "WEREAD_BASE";

/// 真去连的地址。平时就是原样；测试时把前面的主机换掉。
fn real(url: &str) -> String {
    match host::setting(BASE_KEY).filter(|b| !b.trim().is_empty()) {
        Some(b) => format!(
            "{}{}",
            b.trim().trim_end_matches('/'),
            url.strip_prefix(BASE).unwrap_or(url)
        ),
        None => url.to_string(),
    }
}
/// 登录最多等几秒。
const LOGIN_SECS: i64 = 300;
/// 两次上报进度最少隔几秒。
const REPORT_SECS: i64 = 30;
/// 留几章正文。多了删最旧的。
const KEEP_CHAPTERS: usize = 40;
const SHELF_ROWS: usize = 7;
const TOC_ROWS: usize = 9;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Book {
    id: String,
    title: String,
    #[serde(default)]
    author: String,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Chapter {
    uid: i64,
    idx: i64,
    title: String,
    /// 公众号的文章：文章的编号。书的章没有。
    #[serde(default)]
    review: String,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Reading {
    book: Book,
    chapters: Vec<Chapter>,
    /// 在 `chapters` 里是第几个。
    #[serde(default)]
    at: usize,
    /// 这一页第一个字在这章里是第几个字。按字数记，改了一页放几个字也找得回来。
    #[serde(default)]
    offset: usize,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    #[serde(default)]
    cookies: BTreeMap<String, String>,
    #[serde(default)]
    skey_at: i64,
    #[serde(default)]
    shelf: Vec<Book>,
    #[serde(default)]
    reading: Option<Reading>,
    /// 一行放几个汉字、一页放几行。屏和字号归系统，app 量不了，所以让人自己调。
    #[serde(default = "default_cols")]
    cols: usize,
    #[serde(default = "default_rows")]
    rows: usize,
    /// 正文文件的名字，旧的在前。
    #[serde(default)]
    cached: Vec<String>,
}

fn default_cols() -> usize {
    17
}
fn default_rows() -> usize {
    15
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            cookies: BTreeMap::new(),
            skey_at: 0,
            shelf: vec![],
            reading: None,
            cols: default_cols(),
            rows: default_rows(),
            cached: vec![],
        }
    }
}

#[derive(Clone, PartialEq)]
enum View {
    Welcome,
    Login { note: String },
    Otp { note: String },
    Shelf { page: usize },
    Reader,
    Toc { page: usize },
    Format,
    Error { text: String },
    /// 在联网取东西，要等几秒：先让人看到点中了。
    Wait { text: String },
}

#[derive(Clone)]
struct Login {
    uid: String,
    /// 新的那套登录（true）还是老的那套。
    skills: bool,
    deadline: i64,
    otp: String,
    typed: String,
}

struct State {
    saved: Saved,
    view: View,
    login: Option<Login>,
    /// 现在这章分好的页。
    pages: Vec<(usize, Vec<String>)>,
    /// 阅读页给的两个值，上报进度要用。
    psvts: String,
    token: String,
    last_report: i64,
    /// 人点了哪本书，还没去取。
    opening: Option<Book>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(|| {
        let saved: Saved = host::data_read("state.json")
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        State {
            saved,
            view: View::Welcome,
            login: None,
            pages: vec![],
            psvts: String::new(),
            token: String::new(),
            last_report: 0,
            opening: None,
        }
    });
    f(st)
}

fn save(st: &State) {
    if let Ok(b) = serde_json::to_vec(&st.saved) {
        let _ = host::data_write("state.json", &b);
    }
}

fn now() -> i64 {
    host::now().0
}

fn random_u32() -> u32 {
    let b = host::random(4);
    if b.len() == 4 {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        (now() as u32).wrapping_mul(2654435761)
    }
}

// ───────────────────────── 联网 ─────────────────────────

fn logged_in(st: &State) -> bool {
    ["wr_vid", "wr_skey"]
        .iter()
        .all(|k| st.saved.cookies.get(*k).is_some_and(|v| !v.is_empty()))
}

fn cookie_header(st: &State) -> String {
    st.saved
        .cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 回复里设的 cookie 收下。只收 wr_ 开头的。
fn take_cookies(st: &mut State, r: &Reply) {
    for (k, v) in r.cookies() {
        if k.starts_with("wr_") && !v.is_empty() && v != "deleted" {
            if k == "wr_skey" {
                st.saved.skey_at = now();
            }
            st.saved.cookies.insert(k, v);
        }
    }
}

fn send(
    st: &mut State,
    method: &str,
    path: &str,
    body: Option<&Value>,
    referer: &str,
) -> Result<Reply> {
    let cookie = cookie_header(st);
    let url = format!("{BASE}{path}");
    let mut headers: Vec<(&str, &str)> = vec![
        ("User-Agent", proto::UA),
        ("Accept", "application/json, text/plain, */*"),
        ("Referer", referer),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie", &cookie));
    }
    let bytes = body.map(|b| serde_json::to_vec(b).unwrap_or_default());
    if body.is_some() {
        headers.push(("Origin", BASE));
        headers.push(("Content-Type", "application/json;charset=UTF-8"));
    }
    let r = net::http(method, &real(&url), &headers, bytes.as_deref())
        .map_err(|e| anyhow!("连不上微信读书：{e}"))?;
    take_cookies(st, &r);
    Ok(r)
}

/// 服务端说登录过期了没有。
fn expired(r: &Reply) -> bool {
    if r.status == 401 {
        return true;
    }
    let code = r.json()["errCode"].as_i64().unwrap_or(0);
    code == -2012 || code == -2010
}

/// 服务端说太勤了。这时候要停，不换路重试。
fn too_fast(r: &Reply) -> bool {
    r.status == 429 || r.status == 499 || r.json()["errCode"].as_i64() == Some(-2014)
}

/// 续期：换一个新的 wr_skey。
fn renew(st: &mut State) -> Result<()> {
    let r = send(
        st,
        "POST",
        "/web/login/renewal",
        Some(&json!({ "rq": "%2Fweb%2Fbook%2Fread", "ql": false })),
        &format!("{BASE}/"),
    )?;
    let v = r.json();
    if v["succ"].as_i64() == Some(1) {
        st.saved.skey_at = now();
        save(st);
        return Ok(());
    }
    // 续不了不等于登录没了。11-28 真机上：扫码登录（weread-skills 那一套）拿到的登录，续期总是回 -12013，
    // 可是原来的 wr_skey 一个多小时后还管用。那天这里一回 -12013 就把登录清掉，人白白要重新扫码。
    // 所以这里不清。登录到底还在不在，看真的那次请求（`call`）。
    bail!("续期没成：{}", brief(&r))
}

fn brief(r: &Reply) -> String {
    let v = r.json();
    match v["errMsg"].as_str() {
        Some(m) if !m.is_empty() => format!("{m}（{}）", v["errCode"]),
        _ => format!("状态 {}", r.status),
    }
}

/// 要登录的请求：过期了续一次再试。
fn call(
    st: &mut State,
    method: &str,
    path: &str,
    body: Option<&Value>,
    referer: &str,
) -> Result<Reply> {
    if !logged_in(st) {
        bail!("还没登录");
    }
    // wr_skey 大约管九十分钟。过了一小时先续，省一次白跑。
    if st.saved.skey_at > 0 && now() - st.saved.skey_at > 3600 {
        let _ = renew(st);
    }
    let r = send(st, method, path, body, referer)?;
    if too_fast(&r) {
        bail!("微信读书说请求太勤了。过五分钟再试");
    }
    if expired(&r) {
        // 续得上就再来一次。续不上、或者再来一次还是过期：登录真的没了，清掉，让人重新扫码。
        if renew(st).is_ok() {
            let r = send(st, method, path, body, referer)?;
            if !expired(&r) {
                return Ok(r);
            }
        }
        st.saved.cookies.retain(|k, _| k == "wr_fp");
        save(st);
        bail!("登录过期了，要重新扫码");
    }
    Ok(r)
}

fn fetch_shelf(st: &mut State) -> Result<()> {
    let r = call(
        st,
        "GET",
        "/web/shelf/sync",
        None,
        &format!("{BASE}/web/shelf"),
    )?;
    let v = r.json();
    let Some(books) = v["books"].as_array() else {
        bail!("书架取不到：{}", brief(&r))
    };
    let mut list: Vec<(i64, Book)> = books
        .iter()
        .filter_map(|b| {
            let id = b["bookId"].as_str()?.to_string();
            let title = b["title"].as_str()?.to_string();
            Some((
                b["readUpdateTime"].as_i64().unwrap_or(0),
                Book {
                    id,
                    title,
                    author: b["author"].as_str().unwrap_or("").to_string(),
                },
            ))
        })
        .collect();
    // 最近读的在前。服务端另给一份进度，里面的时间更准。
    if let Some(prog) = v["bookProgress"].as_array() {
        for (t, b) in list.iter_mut() {
            if let Some(p) = prog.iter().find(|p| p["bookId"].as_str() == Some(&b.id)) {
                *t = (*t).max(p["updateTime"].as_i64().unwrap_or(0));
            }
        }
    }
    list.sort_by_key(|x| std::cmp::Reverse(x.0));
    st.saved.shelf = list.into_iter().map(|(_, b)| b).collect();
    save(st);
    Ok(())
}

/// 书架上的公众号：编号是 MP_WXS_ 开头的。
fn is_mp(book_id: &str) -> bool {
    book_id.starts_with("MP_WXS_")
}

/// 公众号最新的那一篇，当成只有一章的书。
/// 更早的文章列表（/web/mp/articles）要带网页版算出来的一个签名头，没有它服务端回 -2041。这里取不到。
fn fetch_mp_latest(st: &mut State, book: &Book) -> Result<Vec<Chapter>> {
    let r = call(
        st,
        "GET",
        &format!("/web/mp/cover?bookId={}", proto::uri(&book.id)),
        None,
        &format!("{BASE}/"),
    )?;
    let v = r.json();
    let review = v["reviewId"].as_str().unwrap_or("");
    if review.is_empty() {
        bail!("这个公众号的文章取不到：{}", brief(&r));
    }
    // 存正文用的编号：从文章的编号算一个数，新文章来了就是另一个。
    let uid = review
        .bytes()
        .fold(0i64, |a, b| (a.wrapping_mul(131) + b as i64) & 0x7fff_ffff_ffff);
    Ok(vec![Chapter {
        uid,
        idx: 1,
        title: v["title"].as_str().unwrap_or("最新的一篇").to_string(),
        review: review.to_string(),
    }])
}

/// 公众号文章的正文：网页里 id="js_content" 的那一块。网页有 4 MB，大半是脚本。
fn fetch_mp_text(st: &mut State, ch: &Chapter) -> Result<String> {
    let r = call(
        st,
        "GET",
        &format!("/web/mp/content?reviewId={}", proto::uri(&ch.review)),
        None,
        &format!("{BASE}/"),
    )?;
    let html = r.text();
    let at = html
        .find("id=\"js_content\"")
        .ok_or_else(|| anyhow!("这篇文章的正文找不到。可能是微信改了网页"))?;
    let rest = &html[at..];
    let start = rest.find('>').map(|i| i + 1).unwrap_or(0);
    let rest = &rest[start..];
    let end = rest.find("<script").unwrap_or(rest.len());
    Ok(rest[..end].to_string())
}

fn fetch_chapters(st: &mut State, book: &Book) -> Result<Vec<Chapter>> {
    if is_mp(&book.id) {
        return fetch_mp_latest(st, book);
    }
    let r = call(
        st,
        "POST",
        "/web/book/chapterInfos",
        Some(&json!({ "bookIds": [book.id] })),
        &format!("{BASE}/web/reader/{}", proto::e(&book.id)),
    )?;
    let v = r.json();
    let data = if v["data"].is_array() {
        &v["data"][0]
    } else {
        &v
    };
    let Some(list) = data["updated"].as_array() else {
        bail!("目录取不到：{}", brief(&r))
    };
    let chapters: Vec<Chapter> = list
        .iter()
        .filter_map(|c| {
            Some(Chapter {
                uid: c["chapterUid"].as_i64()?,
                idx: c["chapterIdx"].as_i64().unwrap_or(0),
                title: c["title"].as_str().unwrap_or("").to_string(),
                review: String::new(),
            })
        })
        .collect();
    if chapters.is_empty() {
        bail!("这本书没有目录");
    }
    Ok(chapters)
}

/// 服务端记的进度：读到哪一章、章里第几个字。
fn fetch_progress(st: &mut State, book: &Book) -> Option<(i64, usize)> {
    if is_mp(&book.id) {
        return None;
    }
    let path = format!(
        "/web/book/getProgress?bookId={}&_={}",
        proto::uri(&book.id),
        now() * 1000
    );
    let r = call(
        st,
        "GET",
        &path,
        None,
        &format!("{BASE}/web/reader/{}", proto::e(&book.id)),
    )
    .ok()?;
    let b = &r.json()["book"];
    Some((
        b["chapterUid"].as_i64()?,
        b["chapterOffset"].as_u64().unwrap_or(0) as usize,
    ))
}

fn chapter_key(book: &str, uid: i64) -> String {
    let safe: String = book
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("c-{safe}-{uid}.txt")
}

/// 网页里 `"名字":` 后面的那个值：字符串或数。
fn page_value(html: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\":");
    let rest = &html[html.find(&key)? + key.len()..];
    let rest = rest.trim_start();
    if let Some(s) = rest.strip_prefix('"') {
        return Some(s[..s.find('"')?].to_string());
    }
    let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!n.is_empty()).then_some(n)
}

/// 取一章的正文，分成段。先看存着的。
fn fetch_text(st: &mut State, book: &Book, ch: &Chapter) -> Result<Vec<String>> {
    let key = chapter_key(&book.id, ch.uid);
    let reader_url = format!(
        "{BASE}/web/reader/{}k{}",
        proto::e(&book.id),
        proto::e(&ch.uid.to_string())
    );
    if let Some(b) = host::data_read(&key) {
        // 正文存着，阅读页的两个值没存。上报进度时没有就用空的。
        return Ok(String::from_utf8_lossy(&b)
            .lines()
            .map(str::to_string)
            .collect());
    }
    if is_mp(&book.id) {
        // 公众号不报进度：把上一本书留下的值清掉。
        st.psvts.clear();
        st.token.clear();
        let paras = proto::paragraphs(&fetch_mp_text(st, ch)?);
        if paras.is_empty() {
            bail!("这篇文章是空的（可能只有图）");
        }
        let _ = host::data_write(&key, paras.join("\n").as_bytes());
        st.saved.cached.retain(|k| k != &key);
        st.saved.cached.push(key);
        while st.saved.cached.len() > KEEP_CHAPTERS {
            let old = st.saved.cached.remove(0);
            let _ = host::data_delete(&old);
        }
        save(st);
        return Ok(paras);
    }
    let page = call(
        st,
        "GET",
        &reader_url[BASE.len()..],
        None,
        &format!("{BASE}/"),
    )?;
    let html = page.text();
    let psvts = page_value(&html, "psvts")
        .ok_or_else(|| anyhow!("阅读页里没有要的值。多半是登录过期了，或者微信读书改了网页"))?;
    st.psvts = psvts.clone();
    st.token = page_value(&html, "token").unwrap_or_default();

    let shard = |st: &mut State, name: &str| -> Result<String> {
        let mut ct = now();
        if proto::e(&ct.to_string()) == psvts {
            ct += 1;
        }
        let pc = proto::e(&ct.to_string());
        let r = (random_u32() % 10000) as u64;
        let fields = [
            ("b", proto::e(&book.id)),
            ("c", proto::e(&ch.uid.to_string())),
            ("r", (r * r).to_string()),
            ("st", "0".to_string()),
            ("ct", ct.to_string()),
            ("ps", psvts.clone()),
            ("pc", pc.clone()),
            ("sc", "1".to_string()),
            ("prevChapter", "false".to_string()),
        ];
        let s = proto::sign(&proto::sorted_query(&fields));
        let body = json!({ "b": fields[0].1, "c": fields[1].1, "r": r * r, "st": 0, "ct": ct, "ps": psvts, "pc": pc, "sc": 1, "prevChapter": false, "s": s });
        let r = call(
            st,
            "POST",
            &format!("/web/book/chapter/{name}"),
            Some(&body),
            &reader_url,
        )?;
        Ok(r.text())
    };

    // 分片偶尔有一段对不上（11-28 真机上碰到过一次，重来就好）：解不出来时整章重取一次。
    let mut body = None;
    for attempt in 0..2 {
        let first = shard(st, "e_0")?;
        let t = first.trim();
        // 网文是纯文本的格式：问 e_0 回来一段 JSON，要换成 t_0、t_1。
        let names: &[&str] = if t.starts_with('{') && t.contains("\"bookId\"") {
            &["t_0", "t_1"]
        } else {
            &["e_0", "e_1", "e_3"]
        };
        let mut parts = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let p = if i == 0 && names[0] == "e_0" {
                first.clone()
            } else {
                shard(st, name)?
            };
            let p = p.trim().to_string();
            if p.is_empty() || p == "{}" {
                bail!("这一章读不了。可能没买，或者登录过期了");
            }
            parts.push(p);
        }
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        body = proto::decode_shards(&refs);
        if body.is_some() {
            break;
        }
        let lens: Vec<usize> = parts.iter().map(String::len).collect();
        host::log(&format!("正文解不出来（第 {} 次）：分片 {names:?}，长度 {lens:?}", attempt + 1));
    }
    let body = body.ok_or_else(|| anyhow!("这一章的正文解不出来。可能是微信读书改了网页"))?;
    let paras = proto::paragraphs(&body);
    if paras.is_empty() {
        bail!("这一章是空的");
    }
    let _ = host::data_write(&key, paras.join("\n").as_bytes());
    st.saved.cached.retain(|k| k != &key);
    st.saved.cached.push(key);
    while st.saved.cached.len() > KEEP_CHAPTERS {
        let old = st.saved.cached.remove(0);
        let _ = host::data_delete(&old);
    }
    save(st);
    Ok(paras)
}

/// 打开现在这本书的现在这一章，停在记着的那个字上。
fn load_chapter(st: &mut State) -> Result<()> {
    let Some(rd) = st.saved.reading.clone() else {
        bail!("还没选书")
    };
    let ch = rd
        .chapters
        .get(rd.at)
        .cloned()
        .ok_or_else(|| anyhow!("没有这一章"))?;
    let paras = fetch_text(st, &rd.book, &ch)?;
    st.pages = proto::paginate(&paras, st.saved.cols, st.saved.rows);
    Ok(())
}

fn page_index(st: &State) -> usize {
    let off = st.saved.reading.as_ref().map(|r| r.offset).unwrap_or(0);
    st.pages
        .iter()
        .rposition(|(start, _)| *start <= off)
        .unwrap_or(0)
}

fn open_book(st: &mut State, book: Book) -> Result<()> {
    let same = st
        .saved
        .reading
        .as_ref()
        .is_some_and(|r| r.book.id == book.id);
    let chapters = match fetch_chapters(st, &book) {
        Ok(c) => c,
        // 目录取不到、手里有上次的：接着用。
        Err(e) => match &st.saved.reading {
            Some(r) if same => r.chapters.clone(),
            _ => return Err(e),
        },
    };
    let (mut at, mut offset) = match &st.saved.reading {
        Some(r) if same => (r.at.min(chapters.len() - 1), r.offset),
        _ => (0, 0),
    };
    // 别的设备上读得更靠后：跟过去。
    if let Some((uid, off)) = fetch_progress(st, &book) {
        if let Some(i) = chapters.iter().position(|c| c.uid == uid) {
            if i > at || (i == at && off > offset) || !same {
                at = i;
                offset = off;
            }
        }
    }
    st.saved.reading = Some(Reading {
        book,
        chapters,
        at,
        offset,
    });
    save(st);
    load_chapter(st)?;
    st.last_report = 0;
    report(st, true);
    Ok(())
}

/// 把进度报回去。不等结果。
fn report(st: &mut State, first: bool) {
    let t = now();
    if !first && t - st.last_report < REPORT_SECS {
        return;
    }
    let Some(rd) = st.saved.reading.clone() else {
        return;
    };
    let Some(ch) = rd.chapters.get(rd.at) else {
        return;
    };
    // 这一章的正文是从存着的文件读的：没有阅读页给的值，报不了。
    if st.psvts.is_empty() {
        return;
    }
    let i = page_index(st);
    let summary: String = st
        .pages
        .get(i)
        .map(|(_, ps)| ps.concat().chars().take(20).collect())
        .unwrap_or_default();
    let frac = if st.pages.is_empty() {
        0.0
    } else {
        i as f64 / st.pages.len() as f64
    };
    let pr = (((rd.at as f64 + frac) / rd.chapters.len().max(1) as f64) * 100.0)
        .floor()
        .clamp(0.0, 100.0) as i64;
    let pc = proto::e(&t.to_string());
    let mut fields: Vec<(&str, String)> = vec![
        ("appId", proto::app_id(proto::UA)),
        ("b", proto::e(&rd.book.id)),
        ("c", proto::e(&ch.uid.to_string())),
        ("ci", ch.idx.to_string()),
        ("co", rd.offset.to_string()),
        ("sm", summary.clone()),
        ("pr", pr.to_string()),
        ("ct", t.to_string()),
        ("ps", st.psvts.clone()),
        ("pc", pc.clone()),
    ];
    let mut body = json!({ "appId": fields[0].1, "b": fields[1].1, "c": fields[2].1, "ci": ch.idx, "co": rd.offset, "sm": summary, "pr": pr, "ct": t, "ps": st.psvts, "pc": pc });
    if !first && st.last_report > 0 {
        // 只报真读了的时间。隔太久算人走开了。
        let rt = (t - st.last_report).min(120);
        let (ts, rn) = (t * 1000, random_u32() % 1000);
        let token = if st.token.is_empty() {
            "3c5c8717f3daf09iop3423zafeqoi".to_string()
        } else {
            st.token.clone()
        };
        let sg = proto::sg(ts, rn, &token);
        fields.extend([
            ("rt", rt.to_string()),
            ("ts", ts.to_string()),
            ("rn", rn.to_string()),
            ("sg", sg.clone()),
        ]);
        body["rt"] = json!(rt);
        body["ts"] = json!(ts);
        body["rn"] = json!(rn);
        body["sg"] = json!(sg);
    }
    body["s"] = json!(proto::sign(&proto::sorted_query(&fields)));
    let cookie = cookie_header(st);
    let referer = format!(
        "{BASE}/web/reader/{}k{}",
        proto::e(&rd.book.id),
        proto::e(&ch.uid.to_string())
    );
    let headers = [
        ("User-Agent", proto::UA),
        ("Referer", referer.as_str()),
        ("Origin", BASE),
        ("Content-Type", "application/json;charset=UTF-8"),
        ("Cookie", cookie.as_str()),
    ];
    net::http_start(
        "POST",
        &real(&format!("{BASE}/web/book/read")),
        &headers,
        Some(&serde_json::to_vec(&body).unwrap_or_default()),
        "read",
    );
    st.last_report = t;
}

// ───────────────────────── 登录 ─────────────────────────

fn ensure_fp(st: &mut State) {
    if !st.saved.cookies.contains_key("wr_fp") {
        st.saved
            .cookies
            .insert("wr_fp".into(), random_u32().to_string());
        save(st);
    }
}

/// 开始登录：要一个编号，把二维码推给人，开始问服务端扫了没有。
fn login_start(st: &mut State) -> Result<()> {
    ensure_fp(st);
    st.saved.cookies.retain(|k, _| k == "wr_fp");
    // 新的那套：服务端直接回 token，不靠 Set-Cookie。先试它。
    let _ = send(st, "GET", "/r/weread-skills", None, &format!("{BASE}/"));
    let first = send(
        st,
        "GET",
        "/api/auth/getLoginUid",
        None,
        &format!("{BASE}/r/weread-skills"),
    )
    .ok()
    .and_then(|r| r.json()["uid"].as_str().map(str::to_string));
    let (uid, skills) = match first {
        Some(uid) if !uid.is_empty() => (uid, true),
        _ => {
            let r = send(
                st,
                "POST",
                "/web/login/getuid",
                Some(&json!({})),
                &format!("{BASE}/"),
            )?;
            match r.json()["uid"].as_str() {
                Some(uid) if !uid.is_empty() => (uid.to_string(), false),
                _ => bail!("要不到登录的编号：{}", brief(&r)),
            }
        }
    };
    let url = if skills {
        format!("{BASE}/web/confirm?uid={uid}")
    } else {
        format!("{BASE}/web/confirm?pf=2&uid={uid}")
    };
    let png = qr::png(&url, 8, 4)?;
    host::push(
        Card::image(
            "微信读书登录",
            "image/png",
            &png,
            Some("用微信扫这个码，在手机上点确认".into()),
            "请用微信扫屏上的二维码，在手机上点确认。",
        )
        .with_ref("qr")
        // 系统自己加一个「返回」，所以卡上不放「不登录了」。卡要有一个按钮才不会自己退走。
        .with_actions(&[("login", "换新码")])
        .urgent(),
    );
    st.login = Some(Login {
        uid,
        skills,
        deadline: now() + LOGIN_SECS,
        otp: String::new(),
        typed: String::new(),
    });
    st.view = View::Login {
        note: String::new(),
    };
    host::after(2, "login");
    // 过期单独记一个定时器：问服务端的那条线断了，到点也要告诉人。
    host::after(LOGIN_SECS as u64, "login_deadline");
    Ok(())
}

/// 到点了：问一次扫了没有。
fn login_poll(st: &mut State) {
    let Some(l) = st.login.clone() else { return };
    host::log("登录：问服务端扫了没有");
    if now() > l.deadline {
        login_expired(st);
        return;
    }
    // 这一次问出去没有回音（请求丢了）时，45 秒后自己再问。回音来了会把它改成更早的。
    host::after(45, "login");
    let cookie = cookie_header(st);
    if l.skills {
        let url = format!(
            "{BASE}/api/auth/getLoginInfo?uid={}&otp={}",
            proto::uri(&l.uid),
            proto::uri(&l.otp)
        );
        let referer = format!("{BASE}/r/weread-skills");
        net::http_start(
            "GET",
            &real(&url),
            &[
                ("User-Agent", proto::UA),
                ("Referer", referer.as_str()),
                ("Cookie", cookie.as_str()),
            ],
            None,
            "login",
        );
    } else {
        // 老的那套是长等：服务端攥着这个请求，扫了才回。运行时二十秒超时，超时了再问。
        let body = serde_json::to_vec(&json!({ "uid": l.uid })).unwrap_or_default();
        let referer = format!("{BASE}/");
        let headers = [
            ("User-Agent", proto::UA),
            ("Referer", referer.as_str()),
            ("Origin", BASE),
            ("Content-Type", "application/json;charset=UTF-8"),
            ("Cookie", cookie.as_str()),
        ];
        net::http_start(
            "POST",
            &real(&format!("{BASE}/web/login/getinfo")),
            &headers,
            Some(&body),
            "login",
        );
    }
}

/// 二维码过期了：把屏上的码换成一张说明的卡，给一个换新码的按钮。
fn login_expired(st: &mut State) {
    if st.login.is_none() {
        return;
    }
    login_fail(st, "二维码过期了。点「登录」换一个新码");
    // 记号和二维码那张卡一样：新卡顶掉旧卡，过期的码不留在屏上。
    host::push(
        Card::text("二维码过期了", "二维码过期了。点「换新码」再扫。")
            .with_ref("qr")
            // 系统自己加一个「返回」，卡上只放这一个。
            .with_actions(&[("login", "换新码")])
            .urgent(),
    );
}

fn login_fail(st: &mut State, why: &str) {
    st.login = None;
    host::cancel("login");
    host::cancel("login_deadline");
    st.view = View::Error {
        text: why.to_string(),
    };
}

fn login_done(st: &mut State, vid: &str, access: &str, refresh: &str) {
    st.saved.cookies.insert("wr_vid".into(), vid.to_string());
    st.saved
        .cookies
        .insert("wr_skey".into(), access.to_string());
    if !refresh.is_empty() {
        st.saved.cookies.insert("wr_rt".into(), proto::uri(refresh));
    }
    st.saved.cookies.insert("wr_ql".into(), "0".into());
    st.saved.skey_at = now();
    st.login = None;
    host::cancel("login");
    host::cancel("login_deadline");
    save(st);
    // 记号和二维码那张卡一样：顶掉它。这张没有按钮，过一会儿自己退走，露出书架。
    host::push(Card::notice("微信读书登录好了").with_ref("qr"));
    st.view = match fetch_shelf(st) {
        Ok(()) => View::Shelf { page: 0 },
        Err(e) => View::Error {
            text: e.to_string(),
        },
    };
}

/// 问服务端的那一次回来了。
fn login_reply(st: &mut State, result: Result<Reply>) {
    let Some(l) = st.login.clone() else { return };
    let again = |st: &mut State, secs: u64| {
        if st.login.is_some() {
            host::after(secs, "login");
        }
    };
    let r = match result {
        Ok(r) => r,
        // 服务端攥着请求等人扫，等不到就超时：接着问。断网也是接着问。
        Err(_) => {
            // 错里带着地址，地址里有登录的编号：不记。
            host::log("登录：这一次没等到，接着问");
            return again(st, 1);
        }
    };
    take_cookies(st, &r);
    let v = r.json();
    if l.skills {
        if v["succeed"].as_bool() == Some(true) {
            let vid = match &v["webLoginVid"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let (access, refresh) = (
                v["accessToken"].as_str().unwrap_or(""),
                v["refreshToken"].as_str().unwrap_or(""),
            );
            if vid.is_empty() || vid == "null" || access.is_empty() {
                return login_fail(st, "登录回来的东西不全。再试一次");
            }
            return login_done(st, &vid, access, refresh);
        }
        match v["logicCode"].as_str().unwrap_or("") {
            "NEED_OTP" => {
                if let Some(l) = st.login.as_mut() {
                    l.otp.clear();
                }
                if !matches!(st.view, View::Otp { .. }) {
                    st.view = View::Otp {
                        note: String::new(),
                    };
                }
                // 等人输完验证码再问。
            }
            "OTP_NOT_MATCH" => {
                if let Some(l) = st.login.as_mut() {
                    l.otp.clear();
                    l.typed.clear();
                }
                st.view = View::Otp {
                    note: "验证码不对，再输一次".into(),
                };
            }
            "LOGIN_TIMEOUT" | "OTP_EXPIRED" => login_expired(st),
            _ => again(st, 2),
        }
        return;
    }
    // 老的那套：扫了、确认了，回来的东西里有 vid、skey、code。
    let has = |k: &str| !v[k].is_null() && v[k].as_str() != Some("");
    if !(has("vid") && has("skey") && has("code")) {
        return again(st, 1);
    }
    let mut body = v.clone();
    if let Some(o) = body.as_object_mut() {
        for k in ["redirect_uri", "expireMode", "pf"] {
            o.remove(k);
        }
        o.insert(
            "fp".into(),
            json!(st.saved.cookies.get("wr_fp").cloned().unwrap_or_default()),
        );
    }
    let done = (|| -> Result<(String, String, String)> {
        let r = send(
            st,
            "POST",
            "/web/login/weblogin",
            Some(&body),
            &format!("{BASE}/"),
        )?;
        let w = r.json();
        let vid = match &w["vid"] {
            Value::String(s) => s.clone(),
            Value::Null => bail!("登录没成：{}", brief(&r)),
            other => other.to_string(),
        };
        let access = w["accessToken"]
            .as_str()
            .ok_or_else(|| anyhow!("登录没成：{}", brief(&r)))?
            .to_string();
        let refresh = w["refreshToken"].as_str().unwrap_or("").to_string();
        // 把 token 换成网页的 cookie。服务端设的 cookie 在 take_cookies 里收了。
        let vid_num: Value = vid.parse::<i64>().map(|n| json!(n)).unwrap_or(json!(vid));
        let _ = send(
            st,
            "POST",
            "/web/login/session/init",
            Some(&json!({ "vid": vid_num, "pf": 0, "skey": access, "rt": refresh })),
            &format!("{BASE}/"),
        );
        Ok((vid, access, refresh))
    })();
    match done {
        Ok((vid, access, refresh)) => login_done(st, &vid, &access, &refresh),
        Err(e) => login_fail(st, &e.to_string()),
    }
}

// ───────────────────────── 页 ─────────────────────────

fn pager(page: usize, total: usize, prev: &str, next: &str) -> Node {
    let mut row = Vec::new();
    if page > 0 {
        row.push(Node::button("上一页", prev));
    }
    if page + 1 < total {
        row.push(Node::button("下一页", next).primary());
    }
    Node::row(row)
}

fn render(st: &State) -> Page {
    let (title, tree, spoken) = match &st.view {
        View::Welcome => (
            "微信读书",
            Node::col(vec![
                Node::text("微信读书").size(Size::Title).bold(),
                Node::text("还没登录。点下面的按钮，屏上出二维码，用微信扫。").tone(Tone::Soft),
                Node::fill(),
                Node::button("登录", "login").primary(),
            ]),
            "微信读书还没登录。".to_string(),
        ),
        View::Login { note } => (
            "登录",
            Node::col(vec![
                Node::text("用微信扫二维码").size(Size::Title).bold(),
                Node::text("二维码在这一页上面的卡里。扫了以后在手机上点确认。五分钟里有效。卡收起来了就点「换新码」。")
                    .tone(Tone::Soft),
                Node::text(note.clone()).tone(Tone::Accent),
                Node::fill(),
                Node::row(vec![
                    Node::button("换新码", "login").primary(),
                    Node::button("不登录了", "login_cancel"),
                ]),
            ]),
            "请用微信扫屏上的二维码。".to_string(),
        ),
        View::Otp { note } => {
            let typed = st
                .login
                .as_ref()
                .map(|l| l.typed.clone())
                .unwrap_or_default();
            let digits = |ds: &[u8]| {
                Node::row(
                    ds.iter()
                        .map(|d| Node::button(&d.to_string(), &format!("d{d}")))
                        .collect(),
                )
            };
            (
                "验证码",
                Node::col(vec![
                    Node::text("手机上有一个四位的验证码")
                        .size(Size::Large)
                        .bold(),
                    Node::text(note.clone()).tone(Tone::Accent),
                    Node::text(format!("{typed:_<4}")).size(Size::Title).bold(),
                    digits(&[1, 2, 3]),
                    digits(&[4, 5, 6]),
                    digits(&[7, 8, 9]),
                    Node::row(vec![
                        Node::button("删", "otp_del"),
                        Node::button("0", "d0"),
                        Node::button("不登录了", "login_cancel"),
                    ]),
                ]),
                "请输入手机上的四位验证码。".to_string(),
            )
        }
        View::Shelf { page } => {
            let total = st.saved.shelf.len().div_ceil(SHELF_ROWS).max(1);
            let page = (*page).min(total - 1);
            let rows: Vec<Node> = st
                .saved
                .shelf
                .iter()
                .skip(page * SHELF_ROWS)
                .take(SHELF_ROWS)
                .map(|b| {
                    let mut n = Node::item(b.title.clone()).key(format!("book:{}", b.id));
                    if !b.author.is_empty() {
                        // 作者名字长了会把书名挤出这一行：只留前八个字。
                        let a: String = b.author.chars().take(8).collect();
                        n = n.secondary(if a.len() < b.author.len() { format!("{a}…") } else { a });
                    }
                    if st.saved.reading.as_ref().is_some_and(|r| r.book.id == b.id) {
                        n = n.badge("在读");
                    }
                    n
                })
                .collect();
            let mut col = vec![Node::row(vec![
                Node::text("书架").size(Size::Large).bold(),
                Node::fill(),
                Node::choice(&[("刷新", "refresh"), ("退出登录", "logout")], ""),
            ])];
            if rows.is_empty() {
                col.push(
                    Node::text("书架是空的。先在手机上的微信读书里加几本书。").tone(Tone::Soft),
                );
            } else {
                col.push(Node::group(None, rows));
            }
            col.push(Node::fill());
            col.push(
                Node::text(format!(
                    "第 {} 页，共 {} 页 · {} 本",
                    page + 1,
                    total,
                    st.saved.shelf.len()
                ))
                .size(Size::Small)
                .tone(Tone::Faint),
            );
            col.push(pager(page, total, "shelf_prev", "shelf_next"));
            (
                "书架",
                Node::col(col),
                format!("书架上有 {} 本书。", st.saved.shelf.len()),
            )
        }
        View::Reader => {
            let rd = st.saved.reading.clone().unwrap_or_default();
            let ch = rd.chapters.get(rd.at).cloned().unwrap_or_default();
            let i = page_index(st);
            let paras = st.pages.get(i).map(|p| p.1.clone()).unwrap_or_default();
            let mut col = vec![Node::row(vec![
                Node::text(ch.title.clone())
                    .size(Size::Small)
                    .tone(Tone::Faint),
                Node::fill(),
                Node::choice(
                    &[("书架", "shelf"), ("目录", "toc"), ("排版", "format")],
                    "",
                ),
            ])];
            // 一段的开头空两个字。接着上一页的那半段不空。
            let continued =
                i > 0 && st.pages.get(i).is_some_and(|p| p.0 > 0) && starts_mid_paragraph(st, i);
            for (n, p) in paras.iter().enumerate() {
                let text = if n == 0 && continued {
                    p.clone()
                } else {
                    format!("\u{3000}\u{3000}{p}")
                };
                col.push(Node::text(text).size(Size::Large));
            }
            col.push(Node::fill());
            col.push(
                Node::text(format!(
                    "{} · 第 {} 章，共 {} 章 · 这章第 {} 页，共 {} 页",
                    rd.book.title,
                    rd.at + 1,
                    rd.chapters.len(),
                    i + 1,
                    st.pages.len().max(1)
                ))
                .size(Size::Small)
                .tone(Tone::Faint),
            );
            let mut row = Vec::new();
            if i > 0 || rd.at > 0 {
                row.push(Node::button("上一页", "prev"));
            }
            if i + 1 < st.pages.len() || rd.at + 1 < rd.chapters.len() {
                row.push(Node::button("下一页", "next").primary());
            }
            col.push(Node::row(row));
            ("阅读", Node::col(col).gap(Gap::Small), paras.join(""))
        }
        View::Toc { page } => {
            let rd = st.saved.reading.clone().unwrap_or_default();
            let total = rd.chapters.len().div_ceil(TOC_ROWS).max(1);
            let page = (*page).min(total - 1);
            let rows: Vec<Node> = rd
                .chapters
                .iter()
                .enumerate()
                .skip(page * TOC_ROWS)
                .take(TOC_ROWS)
                .map(|(i, c)| {
                    let n = Node::item(c.title.clone()).key(format!("ch:{i}"));
                    if i == rd.at {
                        n.badge("在读")
                    } else {
                        n
                    }
                })
                .collect();
            (
                "目录",
                Node::col(vec![
                    Node::row(vec![
                        Node::text(rd.book.title.clone()).size(Size::Large).bold(),
                        Node::fill(),
                        Node::choice(&[("回去读", "back")], ""),
                    ]),
                    Node::group(None, rows),
                    Node::fill(),
                    Node::text(format!(
                        "第 {} 页，共 {} 页 · {} 章",
                        page + 1,
                        total,
                        rd.chapters.len()
                    ))
                    .size(Size::Small)
                    .tone(Tone::Faint),
                    pager(page, total, "toc_prev", "toc_next"),
                ]),
                format!("{}的目录，一共 {} 章。", rd.book.title, rd.chapters.len()),
            )
        }
        View::Format => (
            "排版",
            Node::col(vec![
                Node::row(vec![
                    Node::text("排版").size(Size::Large).bold(),
                    Node::fill(),
                    Node::choice(&[("回去读", "back")], ""),
                ]),
                Node::text(
                    "字的大小归系统。这里调一页放多少字。一页没放满，就加；字被切掉了，就减。",
                )
                .tone(Tone::Soft),
                Node::text(format!("一行 {} 个字", st.saved.cols)).size(Size::Large),
                Node::row(vec![
                    Node::button("少一个", "cols-"),
                    Node::button("多一个", "cols+"),
                ]),
                Node::text(format!("一页 {} 行", st.saved.rows)).size(Size::Large),
                Node::row(vec![
                    Node::button("少一行", "rows-"),
                    Node::button("多一行", "rows+"),
                ]),
                Node::fill(),
            ]),
            format!("一行 {} 个字，一页 {} 行。", st.saved.cols, st.saved.rows),
        ),
        View::Wait { text } => (
            "稍等",
            Node::col(vec![
                Node::text("稍等").size(Size::Title).bold(),
                Node::text(text.clone()).tone(Tone::Soft),
                Node::fill(),
            ]),
            text.clone(),
        ),
        View::Error { text } => (
            "出错了",
            Node::col(vec![
                Node::text("没做成").size(Size::Title).bold(),
                Node::text(text.clone()).tone(Tone::Soft),
                Node::fill(),
                Node::row(if logged_in(st) {
                    vec![Node::button("回书架", "shelf").primary()]
                } else {
                    vec![Node::button("登录", "login").primary()]
                }),
            ]),
            text.clone(),
        ),
    };
    Page::new(PAGE, title, tree).with_spoken(spoken)
}

/// 第 i 页的第一段是不是接着上一页的半段。
fn starts_mid_paragraph(st: &State, i: usize) -> bool {
    let Some(rd) = &st.saved.reading else {
        return false;
    };
    let Some(ch) = rd.chapters.get(rd.at) else {
        return false;
    };
    let Some(b) = host::data_read(&chapter_key(&rd.book.id, ch.uid)) else {
        return false;
    };
    let text = String::from_utf8_lossy(&b);
    let start = st.pages[i].0;
    let mut seen = 0;
    for p in text.lines() {
        if seen == start {
            return false;
        }
        seen += p.chars().count();
        if seen > start {
            return true;
        }
    }
    false
}

fn show(st: &State) {
    host::page(render(st));
}

fn fail(st: &mut State, e: anyhow::Error) {
    st.view = View::Error {
        text: e.to_string(),
    };
}

/// 翻一页。到了章的头尾就换章。
fn turn(st: &mut State, forward: bool) -> Result<()> {
    if st.pages.is_empty() {
        load_chapter(st)?;
    }
    let i = page_index(st);
    let Some(rd) = st.saved.reading.as_mut() else {
        bail!("还没选书")
    };
    if forward {
        if i + 1 < st.pages.len() {
            rd.offset = st.pages[i + 1].0;
        } else if rd.at + 1 < rd.chapters.len() {
            rd.at += 1;
            rd.offset = 0;
            st.psvts.clear();
            load_chapter(st)?;
        }
    } else if i > 0 {
        rd.offset = st.pages[i - 1].0;
    } else if rd.at > 0 {
        rd.at -= 1;
        rd.offset = usize::MAX;
        st.psvts.clear();
        load_chapter(st)?;
        // 往回翻到上一章：停在它的最后一页。
        let last = st.pages.last().map(|p| p.0).unwrap_or(0);
        if let Some(rd) = st.saved.reading.as_mut() {
            rd.offset = last;
        }
    }
    save(st);
    report(st, false);
    Ok(())
}

fn on_action(st: &mut State, key: &str, item: Option<&str>) {
    let r: Result<()> = (|| {
        match (key, item) {
            ("login", _) => {
                // 取登录的编号要联网，几秒钟。先把页换掉，人看得到点中了；真去取放在定时器里。
                st.login = None;
                host::cancel("login");
                host::cancel("login_deadline");
                st.view = View::Login {
                    note: "在取二维码，等几秒…".into(),
                };
                host::after(0, "login_begin");
            }
            ("login_cancel", _) => {
                st.login = None;
                host::cancel("login");
                host::cancel("login_deadline");
                st.view = if logged_in(st) {
                    View::Shelf { page: 0 }
                } else {
                    View::Welcome
                };
            }
            ("otp_del", _) => {
                if let Some(l) = st.login.as_mut() {
                    l.typed.pop();
                }
            }
            (d, _) if d.len() == 2 && d.starts_with('d') && d.as_bytes()[1].is_ascii_digit() => {
                if let Some(l) = st.login.as_mut() {
                    if l.typed.len() < 4 {
                        l.typed.push(d.as_bytes()[1] as char);
                    }
                    if l.typed.len() == 4 {
                        l.otp = std::mem::take(&mut l.typed);
                        st.view = View::Otp {
                            note: "在核对".into(),
                        };
                        host::after(1, "login");
                    }
                }
            }
            ("shelf", _) => {
                if st.saved.shelf.is_empty() {
                    fetch_shelf(st)?;
                }
                st.view = View::Shelf { page: 0 };
            }
            ("refresh", _) => {
                fetch_shelf(st)?;
                st.view = View::Shelf { page: 0 };
            }
            ("logout", _) => {
                st.saved.cookies.retain(|k, _| k == "wr_fp");
                st.saved.shelf.clear();
                st.saved.reading = None;
                for k in std::mem::take(&mut st.saved.cached) {
                    let _ = host::data_delete(&k);
                }
                st.pages.clear();
                save(st);
                st.view = View::Welcome;
            }
            ("shelf_prev" | "shelf_next", _) => {
                if let View::Shelf { page } = &mut st.view {
                    *page = if key == "shelf_next" {
                        *page + 1
                    } else {
                        page.saturating_sub(1)
                    };
                }
            }
            ("toc", _) => {
                let at = st.saved.reading.as_ref().map(|r| r.at).unwrap_or(0);
                st.view = View::Toc {
                    page: at / TOC_ROWS,
                };
            }
            ("toc_prev" | "toc_next", _) => {
                if let View::Toc { page } = &mut st.view {
                    *page = if key == "toc_next" {
                        *page + 1
                    } else {
                        page.saturating_sub(1)
                    };
                }
            }
            ("format", _) => st.view = View::Format,
            ("back", _) => {
                if st.pages.is_empty() {
                    load_chapter(st)?;
                }
                st.view = View::Reader;
            }
            ("cols-" | "cols+" | "rows-" | "rows+", _) => {
                match key {
                    "cols-" => st.saved.cols = st.saved.cols.saturating_sub(1).max(6),
                    "cols+" => st.saved.cols = (st.saved.cols + 1).min(60),
                    "rows-" => st.saved.rows = st.saved.rows.saturating_sub(1).max(3),
                    _ => st.saved.rows = (st.saved.rows + 1).min(60),
                }
                save(st);
                st.pages.clear();
            }
            ("next", _) => turn(st, true)?,
            ("prev", _) => turn(st, false)?,
            ("item", Some(k)) => {
                if let Some(id) = k.strip_prefix("book:") {
                    let book = st
                        .saved
                        .shelf
                        .iter()
                        .find(|b| b.id == id)
                        .cloned()
                        .ok_or_else(|| anyhow!("书架上没有这本书"))?;
                    // 取目录、进度、正文要联网，书是几秒，公众号的文章要二十秒。先换页，真去取放在定时器里。
                    st.view = View::Wait {
                        text: if is_mp(&book.id) {
                            format!("在取「{}」最新的一篇，要等二十秒左右…", book.title)
                        } else {
                            format!("在打开《{}》…", book.title)
                        },
                    };
                    st.opening = Some(book);
                    host::after(0, "open");
                } else if let Some(i) = k.strip_prefix("ch:").and_then(|i| i.parse::<usize>().ok())
                {
                    if let Some(rd) = st.saved.reading.as_mut() {
                        rd.at = i.min(rd.chapters.len().saturating_sub(1));
                        rd.offset = 0;
                    }
                    st.psvts.clear();
                    load_chapter(st)?;
                    save(st);
                    st.view = View::Reader;
                    report(st, false);
                }
            }
            _ => {}
        }
        Ok(())
    })();
    if let Err(e) = r {
        fail(st, e);
    }
    show(st);
}

/// 系统转来的事。用原始的 JSON：联网的结果里有响应头，qapp 的 `Event` 不带。
fn on_event(v: &Value) {
    match v["kind"].as_str() {
        Some("action") => {
            let key = v["key"].as_str().unwrap_or("").to_string();
            let item = v["item"].as_str().map(str::to_string);
            with(|st| on_action(st, &key, item.as_deref()));
        }
        Some("timer") if v["tag"].as_str() == Some("login") => with(login_poll),
        Some("timer") if v["tag"].as_str() == Some("open") => with(|st| {
            if let Some(book) = st.opening.take() {
                match open_book(st, book) {
                    Ok(()) => st.view = View::Reader,
                    Err(e) => fail(st, e),
                }
            }
            show(st);
        }),
        Some("timer") if v["tag"].as_str() == Some("login_begin") => with(|st| {
            if let Err(e) = login_start(st) {
                fail(st, e);
            }
            show(st);
        }),
        Some("timer") if v["tag"].as_str() == Some("login_deadline") => with(|st| {
            login_expired(st);
            show(st);
        }),
        // 进度报没报上不要紧，下次翻页再报：只管登录的那个回复。
        Some("http") if v["tag"].as_str() == Some("login") => with(|st| {
            login_reply(st, Reply::parse(v));
            show(st);
        }),
        _ => {}
    }
}

/// 起来的时候交第一页：登录了给书架，没登录给欢迎页。家上的按钮开的就是它。
fn first_page() {
    // 家上的按钮要有一张钉着的卡才算有内容：没有的话，系统不用这个 app 的版面。
    host::push(
        Card::text("点开看书架，接着读", "")
            .with_title("微信读书")
            .with_ref(PAGE)
            .pinned(),
    );
    with(|st| {
        st.view = if !logged_in(st) {
            View::Welcome
        } else if st.saved.reading.is_some() && load_from_cache(st) {
            View::Reader
        } else {
            View::Shelf { page: 0 }
        };
        show(st);
    });
}

/// 上次读的那一章存着：不联网就能接着读。
fn load_from_cache(st: &mut State) -> bool {
    let Some(rd) = st.saved.reading.clone() else {
        return false;
    };
    let Some(ch) = rd.chapters.get(rd.at) else {
        return false;
    };
    let Some(b) = host::data_read(&chapter_key(&rd.book.id, ch.uid)) else {
        return false;
    };
    let paras: Vec<String> = String::from_utf8_lossy(&b)
        .lines()
        .map(str::to_string)
        .collect();
    st.pages = proto::paginate(&paras, st.saved.cols, st.saved.rows);
    true
}

// ───────────────────────── 能力 ─────────────────────────

struct Shelf;
impl Capability for Shelf {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.shelf",
            "联网看微信读书的书架",
            json!({ "type": "object", "properties": {} }),
        )
        .risk(Risk::Remote)
        .preview("联网看微信读书的书架")
        .setting(SettingSpec::text(
            BASE_KEY,
            "测试用的服务器地址",
            "平时空着。写了就不连微信读书，连这个地址",
        ))
        .intent("微信读书 书架")
        .intent("打开 微信读书")
        .intent("我 的 书架")
    }
    fn call(&self, _args: Value) -> Result<Outcome> {
        with(|st| {
            if !logged_in(st) {
                st.view = View::Welcome;
                show(st);
                bail!("微信读书还没登录。在微信读书的页上点登录，用微信扫码");
            }
            fetch_shelf(st)?;
            st.view = View::Shelf { page: 0 };
            show(st);
            let items: Vec<ListItem> = st
                .saved
                .shelf
                .iter()
                .take(8)
                .map(|b| {
                    ListItem::new(b.title.clone())
                        .secondary(b.author.clone())
                        .key(format!("book:{}", b.id))
                })
                .collect();
            let n = st.saved.shelf.len();
            let titles: Vec<&str> = st
                .saved
                .shelf
                .iter()
                .take(3)
                .map(|b| b.title.as_str())
                .collect();
            let spoken = if n == 0 {
                "书架是空的。".to_string()
            } else {
                format!(
                    "书架上有{}本书，最近读的是{}。",
                    spoken::cn_num(n as u64),
                    titles.join("、")
                )
            };
            Ok(Outcome::with_card(
                json!({ "books": st.saved.shelf }),
                format!("看了微信读书的书架：{n} 本"),
                Effect::None,
                Card::list("书架", items, spoken),
            ))
        })
    }
}

struct Open;
impl Capability for Open {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.open",
            "打开书架上的一本书接着读",
            json!({ "type": "object", "properties": { "title": { "type": "string", "description": "书名，或者书名里的几个字。不写就是上次读的那本" } } }),
        )
        .risk(Risk::Remote)
        .preview("打开微信读书里的{title|上次读的书}")
        .intent("接着 读")
        .intent("继续 读书")
        .intent("读 {title:text}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let want = args["title"]
            .as_str()
            .unwrap_or("")
            .trim()
            .trim_matches(['《', '》'])
            .to_string();
        with(|st| {
            if !logged_in(st) {
                bail!("微信读书还没登录");
            }
            let book = if want.is_empty() {
                st.saved
                    .reading
                    .as_ref()
                    .map(|r| r.book.clone())
                    .or_else(|| st.saved.shelf.first().cloned())
            } else {
                if st.saved.shelf.is_empty() {
                    fetch_shelf(st)?;
                }
                st.saved
                    .shelf
                    .iter()
                    .find(|b| b.title == want)
                    .or_else(|| st.saved.shelf.iter().find(|b| b.title.contains(&want)))
                    .cloned()
            };
            let Some(book) = book else {
                bail!("书架上没有这本书")
            };
            open_book(st, book.clone())?;
            st.view = View::Reader;
            show(st);
            let ch = st
                .saved
                .reading
                .as_ref()
                .and_then(|r| r.chapters.get(r.at))
                .map(|c| c.title.clone())
                .unwrap_or_default();
            Ok(Outcome::with_card(
                json!({ "book": book.title, "chapter": ch }),
                format!("打开了《{}》", book.title),
                Effect::None,
                Card::text(
                    format!("《{}》\n{}", book.title, ch),
                    format!("打开了{}，读到{}。", book.title, ch),
                ),
            ))
        })
    }
}

struct Turn;
impl Capability for Turn {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.turn",
            "微信读书翻一页",
            json!({ "type": "object", "properties": { "back": { "type": "boolean", "description": "true 是往回翻" } } }),
        )
        .risk(Risk::Remote)
        .preview("微信读书翻页")
        .intent_with("下一页", json!({ "back": false }))
        .intent_with("翻页", json!({ "back": false }))
        .intent_with("上一页", json!({ "back": true }))
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let back = args["back"].as_bool().unwrap_or(false);
        with(|st| {
            turn(st, !back)?;
            st.view = View::Reader;
            show(st);
            let i = page_index(st);
            Ok(Outcome::silent(
                json!({ "page": i + 1, "pages": st.pages.len() }),
                "微信读书翻了一页",
                Effect::None,
            ))
        })
    }
}

qapp::main!(|app| {
    app.add(Shelf);
    app.add(Open);
    app.add(Turn);
    app.on_event(on_event);
    first_page();
});

#[cfg(test)]
mod tests;
