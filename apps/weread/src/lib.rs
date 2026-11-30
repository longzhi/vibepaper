//! 微信读书：扫码登录，看书架，读书，进度报回去。
//! 腾讯没有公开的接口。这里走网页版的接口，做法和出处在 docs/weread.md。只给自己的账号用。
//!
//! 写法照 QingOS 的 ADR 0062：
//! - 七页，每页一个地址：`login`、`shelf`、`reader?book=<id>`、`toc?book=<id>`、
//!   `search`、`found?q=<要搜的字>`、`book?id=<id>`。
//!   系统来要哪个地址，app 只凭地址和存着的数据交出那一页。app 不记屏上现在是哪一页。
//! - 按钮只去某一页，或调一个能力。人点按钮和 agent 调能力走同一份代码。
//! - 页的状态（在等、出错）app 只报。清单和长文字放不下时，控件自己翻屏。
//!
//! 要留住的数据在 `state.json`。一章的正文一个文件，一本书的封面一个文件。

mod net;
mod proto;
mod qr;

use net::Reply;
use qapp::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

const BASE: &str = "https://weread.qq.com";
/// 这个 app 的名字。家上的卡写完整的地址时用。
const APP: &str = "weread";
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

/// 一个二维码管几秒。
const LOGIN_SECS: i64 = 300;
/// 两次上报进度最少隔几秒。
const REPORT_SECS: i64 = 30;
/// 留几章正文。多了删最旧的。
const KEEP_CHAPTERS: usize = 40;
/// 书架隔多久再取一次。
const SHELF_SECS: i64 = 3600;
/// 服务端说太勤以后，停几秒。
const COOL_SECS: i64 = 300;
/// 封面最大几个字节。大了不存。
const COVER_MAX: usize = 200 * 1024;
/// 家上「最近的书」最多几本。
const RECENT_MAX: usize = 4;

/// 搜索一次取几本。
const SEARCH_COUNT: usize = 20;
/// 从搜索打开、不在书架上的书，最多记几本。多了忘掉最旧的。
const OTHERS_MAX: usize = 20;

/// 下载整本书时，两章之间停几秒。有人批量下载以后，账号的书架接口被停了几天（docs/weread-research.md 第 4 节）。
/// 一分钟一章，比人读得还慢。一本三百章的书要五个小时。
const KEEP_GAP: u64 = 60;
/// 下载时没网，过几秒再试。
const KEEP_RETRY: u64 = 60;
/// 下载的正文一共最多多少字节。Kindle 的状态盘只有 64 MB，登录和书架也存在那里。
const KEEP_BYTES: u64 = 32 * 1024 * 1024;

const NO_NET: &str = "设备没有连上网。连上 Wi‑Fi 以后再试。";
const TOO_FAST: &str = "微信读书说请求太勤了。过五分钟再试。";
const EXPIRED: &str = "登录过期了，要重新扫码。";

// ───────────────────────── 存着的数据 ─────────────────────────

#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Book {
    id: String,
    title: String,
    #[serde(default)]
    author: String,
    /// 封面的地址。服务端没给就是空的。
    #[serde(default)]
    cover: String,
    /// 服务端说读完了。
    #[serde(default)]
    finished: bool,
    /// 服务端记的进度，0 到 100。
    #[serde(default)]
    pct: u8,
    /// 服务端记的上次读的时间。
    #[serde(default)]
    read_at: i64,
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

/// 一本书读到哪。
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Reading {
    #[serde(default)]
    chapters: Vec<Chapter>,
    /// 现在读的章在 `chapters` 里是第几个。
    #[serde(default)]
    at: usize,
    /// 位置：第几段的第几个字。长文字的控件报什么，这里原样存什么。
    #[serde(default)]
    para: u32,
    #[serde(default)]
    ch: u32,
    /// 位置的另一种写法：这一章的第几个字。服务端和旧数据用它。不是 0 时它说了算。
    /// 控件报了位置以后清成 0。
    #[serde(default)]
    offset: usize,
    /// 从后一章往前翻过来的：要显示这一章的最后一屏。
    #[serde(default)]
    end: bool,
    /// 这本书读了百分之几。
    #[serde(default)]
    pct: u8,
    /// 在这台设备上最后一次读的时间。0 是没在这里读过。
    #[serde(default)]
    when: i64,
    /// 人要去的章（编号，或名字的一部分）。目录还没取到时先记着。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    want: String,
}

/// 旧数据：只记一本书，位置是这一章的第几个字。
#[derive(Clone, serde::Deserialize)]
struct OldReading {
    book: Book,
    #[serde(default)]
    chapters: Vec<Chapter>,
    #[serde(default)]
    at: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    #[serde(default)]
    cookies: BTreeMap<String, String>,
    #[serde(default)]
    skey_at: i64,
    #[serde(default)]
    shelf: Vec<Book>,
    /// 书架是什么时候取的。0 是还没取过。
    #[serde(default)]
    shelf_at: i64,
    /// 从搜索打开、不在书架上的书，旧的在前。阅读页和目录要它的书名、作者、封面。
    #[serde(default)]
    others: Vec<Book>,
    /// 每本书读到哪。
    #[serde(default)]
    books: BTreeMap<String, Reading>,
    /// 最近读的是哪本。
    #[serde(default)]
    last: Option<String>,
    /// 正文文件的名字，旧的在前。
    #[serde(default)]
    cached: Vec<String>,
    /// 下载到这台设备上的书：书的编号 → 下到哪了。这些书的正文不删，没网也能读。
    #[serde(default)]
    kept: BTreeMap<String, Kept>,
    /// 旧数据里的那一本。读进来就迁到 `books`，不再写出去。
    #[serde(default, skip_serializing)]
    reading: Option<OldReading>,
}

/// 一本下载的书下到哪了。哪几章有正文，看 `cached` 里有没有它的文件。
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Kept {
    /// 取不到的章（没买、是空的、解不出来）。不再取。
    #[serde(default)]
    skipped: Vec<i64>,
    /// 下载的正文有多少字节。
    #[serde(default)]
    bytes: u64,
    /// 下载为什么停了。空的是没停。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    stopped: String,
    /// 不再接着下（目录取不到）。人删掉下载、再点一次下载才重来。
    #[serde(default)]
    gave_up: bool,
}

// ───────────────────────── 内存里的状态 ─────────────────────────

/// 登录走到哪了。
#[derive(Clone)]
enum LoginState {
    /// 没在登录。
    Idle,
    /// 在取二维码。
    Getting,
    /// 码在屏上，等人扫。
    Shown(Login),
    /// 码过期了。
    Expired,
    /// 没做成，带原因。交一次「出错」的页以后回到 `Idle`。
    Failed(String),
}

#[derive(Clone)]
struct Login {
    uid: String,
    /// 新的那套登录（true）还是老的那套。
    skills: bool,
    deadline: i64,
    png: Vec<u8>,
}

/// 一个发出去、还没回来的请求。登录过期时续一次，再发一遍。
#[derive(Clone)]
struct Pending {
    method: &'static str,
    path: String,
    body: Option<Value>,
    referer: String,
    /// 已经续过一次了。
    renewed: bool,
    /// 这次续期是提前做的：没续成也照发。
    early: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Catalog,
    Progress,
    Text,
    Shard,
}

/// 取一本书现在这一章的正文：目录、进度、阅读页、几段分片，一步一个请求。
#[derive(Clone)]
struct Job {
    seq: u64,
    book: Book,
    step: Step,
    /// 在取哪一章。
    uid: i64,
    psvts: String,
    token: String,
    names: Vec<&'static str>,
    parts: Vec<String>,
    attempt: u8,
    /// 是下载整本书的一步：取的不是现在读的那一章，取到了不报进度，不换页。
    keep: bool,
}

/// 阅读页给的两个值，上报这一章的进度要用。
struct Ticket {
    book: String,
    uid: i64,
    psvts: String,
    token: String,
}

/// 搜到的一本书。
#[derive(Default, Clone)]
struct Found {
    id: String,
    title: String,
    author: String,
    translator: String,
    cover: String,
    intro: String,
    publisher: String,
    /// 推荐值，千分之几。0 是没有。
    rating: u32,
    /// 推荐值旁边的短评：「神作」。
    verdict: String,
}

/// 最近一次搜索的结果。只在内存里。
#[derive(Default)]
struct Search {
    q: String,
    books: Vec<Found>,
    /// 服务端说一共有几本。
    total: usize,
    /// 服务端说后面还有。
    more: bool,
}

/// 一次发出去、还没回来的搜索。
struct SearchWait {
    q: String,
    /// 从第几本开始取。0 是新的搜索。
    from: usize,
    /// 哪一页在等它。
    addr: String,
}

/// 介绍页要的那张封面。不在书架上的书，封面先放在内存里，开始读了才存成文件。
struct Peek {
    id: String,
    url: String,
    /// 哪一页在等它。
    addr: String,
    jpeg: Option<Vec<u8>>,
}

struct State {
    saved: Saved,
    login: LoginState,
    pending: BTreeMap<String, Pending>,
    job: Option<Job>,
    job_seq: u64,
    ticket: Option<Ticket>,
    last_report: i64,
    /// 没取成的事，还没告诉系统的：`shelf`、`book:<id>` 或 `found:<字>` → 原因。交一次「出错」的页就拿走。
    errors: BTreeMap<String, String>,
    shelf_busy: bool,
    /// 这次开机以后书架是什么时候取的。
    shelf_fresh: i64,
    cover_busy: bool,
    /// 这次开机取不到封面的书。
    cover_failed: BTreeSet<String>,
    /// 存着的封面文件。
    covers: BTreeSet<String>,
    /// 这个时间以前不再问服务端。
    cool_until: i64,
    /// 上一次推的两张卡是照什么内容做的。内容没变就不再推。
    card_sig: String,
    search: Search,
    search_wait: Option<SearchWait>,
    /// 搜索的请求的编号。回复的编号不是最新的就不要。
    search_seq: u64,
    peek: Option<Peek>,
    /// 这次开机已经为哪一章取过上报进度要的值：(书, 章)。一章只取一次。
    ticket_tried: Option<(String, i64)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(|| {
        let mut saved: Saved = host::data_read("state.json")
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        migrate(&mut saved);
        // 上次没下完的书：起来以后接着下。
        if !saved.kept.is_empty() {
            host::after(10, "keep");
        }
        State {
            saved,
            login: LoginState::Idle,
            pending: BTreeMap::new(),
            job: None,
            job_seq: 0,
            ticket: None,
            last_report: 0,
            errors: BTreeMap::new(),
            shelf_busy: false,
            shelf_fresh: 0,
            cover_busy: false,
            cover_failed: BTreeSet::new(),
            covers: host::data_list()
                .into_iter()
                .filter(|k| k.starts_with("cover-"))
                .collect(),
            cool_until: 0,
            card_sig: String::new(),
            search: Search::default(),
            search_wait: None,
            search_seq: 0,
            peek: None,
            ticket_tried: None,
        }
    });
    f(st)
}

/// 旧数据只记一本书。把它搬到按书存的地方。
/// 旧的位置是这一章的第几个字：留在 `offset` 里，交页时换成段和字。
fn migrate(saved: &mut Saved) {
    let Some(old) = saved.reading.take() else {
        return;
    };
    let id = old.book.id.clone();
    if id.is_empty() {
        return;
    }
    saved.books.entry(id.clone()).or_insert(Reading {
        at: old.at.min(old.chapters.len().saturating_sub(1)),
        chapters: old.chapters,
        offset: old.offset,
        // 不是 0：这本书在这台设备上读过，服务端的进度不盖掉它。
        when: 1,
        ..Default::default()
    });
    if !saved.shelf.iter().any(|b| b.id == id) {
        saved.shelf.insert(0, old.book);
    }
    saved.last.get_or_insert(id);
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

/// 文件名里只留字母、数字。
fn safe(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn chapter_key(book: &str, uid: i64) -> String {
    format!("c-{}-{uid}.txt", safe(book))
}

fn cover_key(book: &str) -> String {
    format!("cover-{}.jpg", safe(book))
}

fn reader_addr(book: &str) -> String {
    Address::new("reader").with("book", book).tail()
}

fn toc_addr(book: &str) -> String {
    Address::new("toc").with("book", book).tail()
}

fn found_addr(q: &str) -> String {
    Address::new("found").with("q", q).tail()
}

/// 一本书的介绍页。`q` 是从哪一次搜索来的。
fn book_addr(id: &str, q: Option<&str>) -> String {
    let a = Address::new("book").with("id", id);
    match q {
        Some(q) => a.with("q", q).tail(),
        None => a.tail(),
    }
}

fn on_shelf(st: &State, id: &str) -> bool {
    st.saved.shelf.iter().any(|b| b.id == id)
}

/// 一本能读的书：书架上的，或从搜索打开过的。
fn book_of(st: &State, id: &str) -> Option<Book> {
    let mut all = st.saved.shelf.iter().chain(&st.saved.others);
    all.find(|b| b.id == id).cloned()
}

/// 存着的一章正文，分成段。开头和章名一样的那一段不要：章名由长文字的控件画。
fn chapter_paras(book: &str, ch: &Chapter) -> Option<Vec<String>> {
    let b = host::data_read(&chapter_key(book, ch.uid))?;
    let mut paras: Vec<String> = String::from_utf8_lossy(&b)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if paras.len() > 1 && paras[0] == ch.title.trim() {
        paras.remove(0);
    }
    Some(paras)
}

/// 一个位置前面有几个字。
fn chars_before(paras: &[String], para: u32, ch: u32) -> usize {
    let p = para as usize;
    let whole: usize = paras.iter().take(p).map(|s| s.chars().count()).sum();
    whole + paras.get(p).map_or(0, |s| (ch as usize).min(s.chars().count()))
}

/// 「这一章的第几个字」换成「第几段的第几个字」。超出了就是最后一段的开头。
fn locate(paras: &[String], offset: usize) -> (u32, u32) {
    let mut left = offset;
    for (i, p) in paras.iter().enumerate() {
        let n = p.chars().count();
        if left < n {
            return (i as u32, left as u32);
        }
        left -= n;
    }
    (paras.len().saturating_sub(1) as u32, 0)
}

/// 这本书读了百分之几：现在是第 `at` 章（共 `n` 章），这一章读了 `done` 个字（共 `total` 个）。
fn percent(at: usize, n: usize, done: usize, total: usize) -> u8 {
    let frac = if total == 0 { 0.0 } else { done as f64 / total as f64 };
    (((at as f64 + frac) / n.max(1) as f64) * 100.0)
        .floor()
        .clamp(0.0, 100.0) as u8
}

/// 一本书读了百分之几：在这台设备上读过的看这里记的，没读过的看服务端记的。
fn pct_of(st: &State, b: &Book) -> u8 {
    if b.finished {
        return 100;
    }
    match st.saved.books.get(&b.id) {
        Some(rd) if rd.when > 0 => rd.pct,
        _ => b.pct,
    }
}

/// 家上「接着读」的那一本：最近读的；没有时是书架上读过的头一本。
fn current(st: &State) -> Option<Book> {
    st.saved
        .last
        .as_ref()
        .and_then(|id| book_of(st, id))
        .or_else(|| st.saved.shelf.iter().find(|b| pct_of(st, b) > 0).cloned())
}

// ───────────────────────── 联网：等回复的（给能力和登录用） ─────────────────────────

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

/// 登录没了：只留设备的指纹。
fn drop_session(st: &mut State) {
    st.saved.cookies.retain(|k, _| k == "wr_fp");
    save(st);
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
    // 运行时给的错里带着地址，地址里可能有登录的编号：不往外传。
    let r = net::http(method, &real(&url), &headers, bytes.as_deref())
        .map_err(|_| anyhow!(NO_NET))?;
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

const RENEW_PATH: &str = "/web/login/renewal";

fn renew_body() -> Value {
    json!({ "rq": "%2Fweb%2Fbook%2Fread", "ql": false })
}

/// 续期的回复：续上了是 Ok(true)，没续上是 Ok(false)。
/// 续不了不等于登录没了。11-28 真机上：扫码登录拿到的登录，续期总是回 -12013，可是原来的 wr_skey 一个多小时后还管用。
/// 所以这里不清登录。登录到底还在不在，看真的那次请求：它也说过期，才清。
fn renew_result(st: &mut State, r: &Reply) -> Result<bool> {
    let v = r.json();
    if v["succ"].as_i64() == Some(1) {
        st.saved.skey_at = now();
        save(st);
        return Ok(true);
    }
    Ok(false)
}

/// 续期：换一个新的 wr_skey。
fn renew(st: &mut State) -> Result<()> {
    let r = send(st, "POST", RENEW_PATH, Some(&renew_body()), &format!("{BASE}/"))?;
    if !renew_result(st, &r)? {
        bail!("续期没成：{}", brief(&r));
    }
    Ok(())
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
    if now() < st.cool_until {
        bail!(TOO_FAST);
    }
    // wr_skey 大约管九十分钟。过了一小时先续，省一次白跑。
    if st.saved.skey_at > 0 && now() - st.saved.skey_at > 3600 {
        let _ = renew(st);
    }
    let r = send(st, method, path, body, referer)?;
    if too_fast(&r) {
        st.cool_until = now() + COOL_SECS;
        bail!(TOO_FAST);
    }
    if expired(&r) {
        // 续得上就再来一次。续不上、或者再来一次还是过期：登录真的没了，清掉，让人重新扫码。
        if renew(st).is_ok() {
            let r = send(st, method, path, body, referer)?;
            if !expired(&r) {
                return Ok(r);
            }
        }
        drop_session(st);
        bail!(EXPIRED);
    }
    Ok(r)
}

// ───────────────────────── 联网：不等回复的（给页用） ─────────────────────────

fn fire(st: &State, tag: &str, method: &str, path: &str, body: Option<&Value>, referer: &str) -> bool {
    let cookie = cookie_header(st);
    let url = format!("{BASE}{path}");
    let mut headers: Vec<(&str, &str)> = vec![
        ("User-Agent", proto::UA),
        ("Accept", "application/json, text/plain, */*"),
        ("Referer", referer),
        ("Cookie", &cookie),
    ];
    let bytes = body.map(|b| serde_json::to_vec(b).unwrap_or_default());
    if body.is_some() {
        headers.push(("Origin", BASE));
        headers.push(("Content-Type", "application/json;charset=UTF-8"));
    }
    net::http_start(method, &real(&url), &headers, bytes.as_deref(), tag)
}

fn fire_pending(st: &State, tag: &str, p: &Pending) -> bool {
    fire(st, tag, p.method, &p.path, p.body.as_ref(), &p.referer)
}

fn fire_renew(st: &State, tag: &str) -> bool {
    let body = renew_body();
    fire(st, &format!("renew:{tag}"), "POST", RENEW_PATH, Some(&body), &format!("{BASE}/"))
}

/// 发一个要登录的请求，不等。回复到了走 [`deliver`]，带着这个 `tag`。
fn start(
    st: &mut State,
    tag: &str,
    method: &'static str,
    path: &str,
    body: Option<Value>,
    referer: &str,
) -> Result<()> {
    if !logged_in(st) {
        bail!("还没登录");
    }
    if now() < st.cool_until {
        bail!(TOO_FAST);
    }
    let mut p = Pending {
        method,
        path: path.to_string(),
        body,
        referer: referer.to_string(),
        renewed: false,
        early: false,
    };
    // wr_skey 大约管九十分钟。过了一小时先续，省一次白跑。
    let sent = if st.saved.skey_at > 0 && now() - st.saved.skey_at > 3600 {
        p.early = true;
        fire_renew(st, tag)
    } else {
        fire_pending(st, tag, &p)
    };
    if !sent {
        bail!(NO_NET);
    }
    st.pending.insert(tag.to_string(), p);
    Ok(())
}

/// 一个不等的请求回来了。这里管续期和限流，别的交给 [`deliver`]。
fn on_http(st: &mut State, tag: &str, result: Result<Reply>) {
    if tag == "login" {
        return login_reply(st, result);
    }
    if tag == "read" {
        // 进度报没报上不要紧，下次再报。
        if let Ok(r) = result {
            take_cookies(st, &r);
        }
        return;
    }
    if let Some(id) = tag.strip_prefix("cover:") {
        return cover_reply(st, id, result);
    }
    if let Some(seq) = tag.strip_prefix("search:") {
        return search_reply(st, seq.parse().unwrap_or(0), result);
    }
    if let Some(orig) = tag.strip_prefix("renew:") {
        let Some(mut p) = st.pending.get(orig).cloned() else {
            return;
        };
        let renewed = match result {
            Ok(r) => {
                take_cookies(st, &r);
                match renew_result(st, &r) {
                    Ok(ok) => ok,
                    Err(e) => {
                        st.pending.remove(orig);
                        return deliver(st, orig, Err(e));
                    }
                }
            }
            Err(_) => false,
        };
        if !renewed && !p.early {
            // 真的那次请求说过期了，续也续不上：登录没了。
            st.pending.remove(orig);
            drop_session(st);
            return deliver(st, orig, Err(anyhow!(EXPIRED)));
        }
        p.renewed = renewed;
        p.early = false;
        if fire_pending(st, orig, &p) {
            st.pending.insert(orig.to_string(), p);
        } else {
            st.pending.remove(orig);
            deliver(st, orig, Err(anyhow!(NO_NET)));
        }
        return;
    }
    let Some(p) = st.pending.remove(tag) else {
        return;
    };
    let r = match result {
        Ok(r) => r,
        Err(_) => return deliver(st, tag, Err(anyhow!(NO_NET))),
    };
    take_cookies(st, &r);
    if too_fast(&r) {
        st.cool_until = now() + COOL_SECS;
        return deliver(st, tag, Err(anyhow!(TOO_FAST)));
    }
    if expired(&r) {
        if p.renewed || !fire_renew(st, tag) {
            // 续过了还说过期：登录没了。
            if p.renewed {
                drop_session(st);
            }
            return deliver(st, tag, Err(anyhow!(EXPIRED)));
        }
        st.pending.insert(tag.to_string(), p);
        return;
    }
    deliver(st, tag, Ok(r));
}

/// 一个要登录的请求有结果了。
fn deliver(st: &mut State, tag: &str, res: Result<Reply>) {
    if tag == "shelf" {
        shelf_reply(st, res);
    } else if let Some(seq) = tag.strip_prefix("job:") {
        job_reply(st, seq.parse().unwrap_or(0), res);
    } else if let Some(rest) = tag.strip_prefix("ticket:") {
        ticket_reply(st, rest, res);
    } else if let Some(id) = tag.strip_prefix("progress:") {
        if let Ok(r) = res {
            if apply_progress(st, id, &r) {
                qapp::changed(&reader_addr(id));
            }
        }
    }
}

// ───────────────────────── 书架 ─────────────────────────

/// 书架的回复存下来。回 true 是和存着的不一样。
fn parse_shelf(st: &mut State, r: &Reply) -> Result<bool> {
    let v = r.json();
    let Some(books) = v["books"].as_array() else {
        bail!("书架取不到：{}", brief(r))
    };
    let prog = v["bookProgress"].as_array().cloned().unwrap_or_default();
    let mut list: Vec<Book> = books
        .iter()
        .filter_map(|b| {
            let id = b["bookId"].as_str()?.to_string();
            let mut book = Book {
                title: b["title"].as_str()?.to_string(),
                author: b["author"].as_str().unwrap_or("").to_string(),
                cover: b["cover"].as_str().unwrap_or("").to_string(),
                finished: b["finishReading"].as_i64() == Some(1),
                pct: 0,
                read_at: b["readUpdateTime"].as_i64().unwrap_or(0),
                id,
            };
            // 服务端另给一份进度，里面的时间更准。
            if let Some(p) = prog.iter().find(|p| p["bookId"].as_str() == Some(&book.id)) {
                book.read_at = book.read_at.max(p["updateTime"].as_i64().unwrap_or(0));
                book.pct = p["progress"].as_i64().unwrap_or(0).clamp(0, 100) as u8;
            }
            Some(book)
        })
        .collect();
    // 最近读的在前。
    list.sort_by_key(|b| std::cmp::Reverse(b.read_at));
    let differs = list != st.saved.shelf;
    st.saved.shelf = list;
    st.saved.shelf_at = now();
    st.shelf_fresh = now();
    save(st);
    Ok(differs)
}

/// 联网取书架，等到回来。
fn fetch_shelf(st: &mut State) -> Result<()> {
    let r = call(st, "GET", "/web/shelf/sync", None, &format!("{BASE}/web/shelf"))?;
    if parse_shelf(st, &r)? {
        qapp::changed("shelf");
    }
    covers_next(st);
    Ok(())
}

/// 联网取书架，不等。
fn shelf_begin(st: &mut State) -> Result<()> {
    if st.shelf_busy {
        return Ok(());
    }
    start(st, "shelf", "GET", "/web/shelf/sync", None, &format!("{BASE}/web/shelf"))?;
    st.shelf_busy = true;
    Ok(())
}

fn shelf_reply(st: &mut State, res: Result<Reply>) {
    st.shelf_busy = false;
    let first = st.saved.shelf_at == 0;
    match res.and_then(|r| parse_shelf(st, &r)) {
        Ok(differs) => {
            if differs || first {
                qapp::changed("shelf");
            }
            covers_next(st);
        }
        Err(e) => {
            // 手里有上次的书架：接着用，这一个小时不再取。
            st.shelf_fresh = now();
            if first || !logged_in(st) {
                st.errors.insert("shelf".into(), e.to_string());
                qapp::changed("shelf");
            }
        }
    }
}

/// 取下一张封面。一次只取一张。先取介绍页要的那一张，再取书架上的和从搜索打开过的。
/// 已经有的不取，这次开机取不到的不再取。
fn covers_next(st: &mut State) {
    if st.cover_busy {
        return;
    }
    let wanted = |id: &str, url: &str| {
        !url.is_empty() && !st.covers.contains(&cover_key(id)) && !st.cover_failed.contains(id)
    };
    let peek = st
        .peek
        .as_ref()
        .filter(|p| p.jpeg.is_none() && wanted(&p.id, &p.url))
        .map(|p| (p.id.clone(), p.url.clone()));
    let next = peek.or_else(|| {
        let mut all = st.saved.shelf.iter().chain(&st.saved.others);
        all.find(|b| wanted(&b.id, &b.cover)).map(|b| (b.id.clone(), b.cover.clone()))
    });
    let Some((id, url)) = next else { return };
    // 封面在别的主机上：不带 cookie。
    let sent = net::http_start(
        "GET",
        &real(&url),
        &[("User-Agent", proto::UA)],
        None,
        &format!("cover:{id}"),
    );
    if sent {
        st.cover_busy = true;
    } else {
        st.cover_failed.insert(id);
    }
}

fn cover_reply(st: &mut State, id: &str, result: Result<Reply>) {
    st.cover_busy = false;
    let jpeg = result.ok().filter(|r| {
        r.status == 200 && r.body.len() <= COVER_MAX && r.body.starts_with(&[0xff, 0xd8])
    });
    let key = cover_key(id);
    // 能读的书的封面存成文件。只是在介绍页上看的，放在内存里。
    let keep = book_of(st, id).is_some();
    let mut got = false;
    if let Some(r) = jpeg {
        if !keep {
            got = true;
        } else if host::data_write(&key, &r.body).is_ok() {
            st.covers.insert(key);
            got = true;
            if on_shelf(st, id) {
                qapp::changed("shelf");
            }
        }
        if let Some(p) = st.peek.as_mut().filter(|p| p.id == id && got) {
            p.jpeg = (!keep).then_some(r.body);
            qapp::changed(&p.addr);
        }
    }
    if !got {
        st.cover_failed.insert(id.to_string());
    }
    covers_next(st);
}

// ───────────────────────── 搜索 ─────────────────────────

/// 发一次搜索，不等。这个接口不用登录，所以不带 cookie。`from` 是已经有几本。
fn search_begin(st: &mut State, q: &str, from: usize, addr: &str) -> Result<()> {
    if now() < st.cool_until {
        bail!(TOO_FAST);
    }
    let mut url = format!("{BASE}/web/search/global?keyword={}", proto::uri(q));
    if from > 0 {
        url.push_str(&format!("&maxIdx={from}&count={SEARCH_COUNT}"));
    }
    st.search_seq += 1;
    let referer = format!("{BASE}/");
    let sent = net::http_start(
        "GET",
        &real(&url),
        &[
            ("User-Agent", proto::UA),
            ("Accept", "application/json, text/plain, */*"),
            ("Referer", referer.as_str()),
        ],
        None,
        &format!("search:{}", st.search_seq),
    );
    if !sent {
        bail!(NO_NET);
    }
    st.search_wait = Some(SearchWait { q: q.to_string(), from, addr: addr.to_string() });
    Ok(())
}

/// 搜索的回复里的书。没有编号或书名的不要。
fn parse_found(v: &Value) -> Vec<Found> {
    let text = |b: &Value, k: &str| b[k].as_str().unwrap_or("").trim().to_string();
    v["books"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|x| {
                    let b = &x["bookInfo"];
                    let (id, title) = (text(b, "bookId"), text(b, "title"));
                    (!id.is_empty() && !title.is_empty()).then(|| Found {
                        id,
                        title,
                        author: text(b, "author"),
                        translator: text(b, "translator"),
                        cover: text(b, "cover"),
                        intro: text(b, "intro"),
                        publisher: text(b, "publisher"),
                        rating: b["newRating"].as_u64().unwrap_or(0) as u32,
                        verdict: text(&b["newRatingDetail"], "title"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 搜索的回复到了：存在内存里，告诉系统等它的那一页变了。
fn search_reply(st: &mut State, seq: u64, result: Result<Reply>) {
    if seq != st.search_seq {
        return;
    }
    let Some(w) = st.search_wait.take() else {
        return;
    };
    let done = (|| -> Result<()> {
        let r = result.map_err(|_| anyhow!(NO_NET))?;
        if too_fast(&r) {
            st.cool_until = now() + COOL_SECS;
            bail!(TOO_FAST);
        }
        let v = r.json();
        if r.status != 200 || !v.is_object() || v["errCode"].as_i64().unwrap_or(0) != 0 {
            bail!("微信读书没有给结果：{}。", brief(&r));
        }
        let books = parse_found(&v);
        let more = v["hasMore"].as_i64() == Some(1) || v["hasMore"].as_bool() == Some(true);
        let total = v["totalCount"].as_u64().unwrap_or(0) as usize;
        if w.from == 0 || st.search.q != w.q {
            st.search = Search { q: w.q.clone(), books, total, more };
        } else {
            let before = st.search.books.len();
            for b in books {
                if !st.search.books.iter().any(|x| x.id == b.id) {
                    st.search.books.push(b);
                }
            }
            // 说后面还有，可是一本新的都没给：当成没有了，不再问。
            st.search.more = more && st.search.books.len() > before;
        }
        st.search.total = st.search.total.max(st.search.books.len());
        Ok(())
    })();
    match done {
        Ok(()) => st.errors.remove(&format!("found:{}", w.q)),
        Err(e) => st.errors.insert(format!("found:{}", w.q), e.to_string()),
    };
    qapp::changed(&w.addr);
}

/// 搜到的一本书旁边的短字：「90.4% · 神作」。没有推荐值就没有。
fn rating_note(b: &Found) -> Option<String> {
    if b.rating == 0 {
        return None;
    }
    let pct = format!("{}.{}%", b.rating / 10, b.rating % 10);
    Some(if b.verdict.is_empty() { pct } else { format!("{pct} · {}", b.verdict) })
}

/// 从搜索打开一本不在书架上的书：记下阅读页要的书名、作者、封面。
/// 只记在这台设备上。不往微信读书的书架上加。
fn adopt(st: &mut State, id: &str) -> Option<Book> {
    let f = st.search.books.iter().find(|b| b.id == id)?;
    let book = Book {
        id: f.id.clone(),
        title: f.title.clone(),
        author: f.author.clone(),
        cover: f.cover.clone(),
        ..Default::default()
    };
    st.saved.others.retain(|b| b.id != book.id);
    st.saved.others.push(book.clone());
    while st.saved.others.len() > OTHERS_MAX {
        // 忘掉最旧的那一本。最近读的那本留着。
        let i = st
            .saved
            .others
            .iter()
            .position(|b| st.saved.last.as_deref() != Some(b.id.as_str()))
            .unwrap_or(0);
        let old = st.saved.others.remove(i);
        if !on_shelf(st, &old.id) {
            st.saved.books.remove(&old.id);
            let key = cover_key(&old.id);
            if st.covers.remove(&key) {
                let _ = host::data_delete(&key);
            }
        }
    }
    // 介绍页上已经取到的封面：存成文件。
    let jpeg = st.peek.as_mut().filter(|p| p.id == id).and_then(|p| p.jpeg.take());
    if let Some(jpeg) = jpeg {
        let key = cover_key(id);
        if host::data_write(&key, &jpeg).is_ok() {
            st.covers.insert(key);
        }
    }
    save(st);
    Some(book)
}

// ───────────────────────── 目录、进度、正文 ─────────────────────────

/// 书架上的公众号：编号是 MP_WXS_ 开头的。
fn is_mp(book_id: &str) -> bool {
    book_id.starts_with("MP_WXS_")
}

/// 公众号最新的那一篇，当成只有一章的书。
/// 更早的文章列表（/web/mp/articles）要带网页版算出来的一个签名头，没有它服务端回 -2041。这里取不到。
fn parse_mp_cover(r: &Reply) -> Result<Vec<Chapter>> {
    let v = r.json();
    let review = v["reviewId"].as_str().unwrap_or("");
    if review.is_empty() {
        bail!("这个公众号的文章取不到：{}", brief(r));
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
fn mp_text(html: &str) -> Result<&str> {
    let at = html
        .find("id=\"js_content\"")
        .ok_or_else(|| anyhow!("这篇文章的正文找不到。可能是微信改了网页。"))?;
    let rest = &html[at..];
    let start = rest.find('>').map(|i| i + 1).unwrap_or(0);
    let rest = &rest[start..];
    let end = rest.find("<script").unwrap_or(rest.len());
    Ok(&rest[..end])
}

fn parse_chapters(r: &Reply) -> Result<Vec<Chapter>> {
    let v = r.json();
    let data = if v["data"].is_array() {
        &v["data"][0]
    } else {
        &v
    };
    let Some(list) = data["updated"].as_array() else {
        bail!("目录取不到：{}", brief(r))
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
        bail!("这本书没有目录。");
    }
    Ok(chapters)
}

/// 人说的章：编号，或名字的一部分。
fn find_chapter(chapters: &[Chapter], want: &str) -> Option<usize> {
    let want = want.trim();
    chapters
        .iter()
        .position(|c| c.uid.to_string() == want)
        .or_else(|| chapters.iter().position(|c| c.title == want))
        .or_else(|| chapters.iter().position(|c| c.title.contains(want)))
}

/// 换到第 `i` 章。位置回到开头；`end` 是 true 时显示这一章的最后一屏。
fn set_chapter(rd: &mut Reading, i: usize, end: bool) {
    rd.at = i;
    rd.para = 0;
    rd.ch = 0;
    rd.offset = 0;
    rd.end = end;
    if !end {
        rd.pct = percent(i, rd.chapters.len(), 0, 1);
    }
}

/// 服务端记的进度：读到哪一章、章里第几个字。别的设备上读得更靠后，或者这里还没读过：跟过去。
/// 回 true 是位置变了。
fn apply_progress(st: &mut State, id: &str, r: &Reply) -> bool {
    let v = r.json();
    let b = &v["book"];
    let Some(uid) = b["chapterUid"].as_i64() else {
        return false;
    };
    let Some(rd) = st.saved.books.get_mut(id) else {
        return false;
    };
    let Some(i) = rd.chapters.iter().position(|c| c.uid == uid) else {
        return false;
    };
    if rd.when > 0 && i <= rd.at {
        return false;
    }
    set_chapter(rd, i, false);
    rd.offset = b["chapterOffset"].as_u64().unwrap_or(0) as usize;
    if let Some(p) = b["progress"].as_i64() {
        rd.pct = p.clamp(0, 100) as u8;
    }
    save(st);
    true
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

fn reader_url(book: &str, uid: i64) -> String {
    format!(
        "{BASE}/web/reader/{}k{}",
        proto::e(book),
        proto::e(&uid.to_string())
    )
}

/// 取一段分片的请求体。
fn shard_body(book: &str, uid: i64, psvts: &str) -> Value {
    let mut ct = now();
    if proto::e(&ct.to_string()) == psvts {
        ct += 1;
    }
    let pc = proto::e(&ct.to_string());
    let r = (random_u32() % 10000) as u64;
    let fields = [
        ("b", proto::e(book)),
        ("c", proto::e(&uid.to_string())),
        ("r", (r * r).to_string()),
        ("st", "0".to_string()),
        ("ct", ct.to_string()),
        ("ps", psvts.to_string()),
        ("pc", pc.clone()),
        ("sc", "1".to_string()),
        ("prevChapter", "false".to_string()),
    ];
    let s = proto::sign(&proto::sorted_query(&fields));
    json!({ "b": fields[0].1, "c": fields[1].1, "r": r * r, "st": 0, "ct": ct, "ps": psvts, "pc": pc, "sc": 1, "prevChapter": false, "s": s })
}

/// 开始取一本书现在这一章的正文。同一时刻只取一本。
fn job_begin(st: &mut State, book: Book) -> Result<()> {
    if !logged_in(st) {
        bail!("还没登录");
    }
    if now() < st.cool_until {
        bail!(TOO_FAST);
    }
    st.pending.retain(|k, _| !k.starts_with("job:"));
    st.job_seq += 1;
    let has_catalog = st
        .saved
        .books
        .get(&book.id)
        .is_some_and(|rd| !rd.chapters.is_empty());
    let mut job = Job {
        seq: st.job_seq,
        book,
        step: Step::Catalog,
        uid: 0,
        psvts: String::new(),
        token: String::new(),
        names: vec![],
        parts: vec![],
        attempt: 0,
        keep: false,
    };
    if has_catalog {
        enter_text(st, &mut job)?;
    }
    st.job = Some(job);
    job_send(st).inspect_err(|_| st.job = None)
}

/// 下一步是取正文：记下取哪一章。
fn enter_text(st: &State, job: &mut Job) -> Result<()> {
    let ch = st
        .saved
        .books
        .get(&job.book.id)
        .and_then(|rd| rd.chapters.get(rd.at))
        .ok_or_else(|| anyhow!("没有这一章。"))?;
    job.uid = ch.uid;
    job.step = Step::Text;
    Ok(())
}

/// 发这一步的请求。
fn job_send(st: &mut State) -> Result<()> {
    let Some(job) = st.job.clone() else {
        return Ok(());
    };
    let tag = format!("job:{}", job.seq);
    let id = job.book.id.as_str();
    let home = format!("{BASE}/");
    let book_url = format!("{BASE}/web/reader/{}", proto::e(id));
    match job.step {
        Step::Catalog if is_mp(id) => {
            let path = format!("/web/mp/cover?bookId={}", proto::uri(id));
            start(st, &tag, "GET", &path, None, &home)
        }
        Step::Catalog => start(
            st,
            &tag,
            "POST",
            "/web/book/chapterInfos",
            Some(json!({ "bookIds": [id] })),
            &book_url,
        ),
        Step::Progress => {
            let path = format!(
                "/web/book/getProgress?bookId={}&_={}",
                proto::uri(id),
                now() * 1000
            );
            start(st, &tag, "GET", &path, None, &book_url)
        }
        Step::Text if is_mp(id) => {
            let review = st
                .saved
                .books
                .get(id)
                .and_then(|rd| rd.chapters.iter().find(|c| c.uid == job.uid))
                .map(|c| c.review.clone())
                .unwrap_or_default();
            let path = format!("/web/mp/content?reviewId={}", proto::uri(&review));
            start(st, &tag, "GET", &path, None, &home)
        }
        Step::Text => {
            let url = reader_url(id, job.uid);
            start(st, &tag, "GET", &url[BASE.len()..], None, &home)
        }
        Step::Shard => {
            let name = job.names.get(job.parts.len()).copied().unwrap_or("e_0");
            start(
                st,
                &tag,
                "POST",
                &format!("/web/book/chapter/{name}"),
                Some(shard_body(id, job.uid, &job.psvts)),
                &reader_url(id, job.uid),
            )
        }
    }
}

fn job_fail(st: &mut State, e: anyhow::Error) {
    let Some(job) = st.job.take() else { return };
    if job.keep {
        return keep_fail(st, &job, e);
    }
    keep_later(st, KEEP_GAP);
    st.errors
        .insert(format!("book:{}", job.book.id), e.to_string());
    qapp::changed(&reader_addr(&job.book.id));
}

/// 这一步的回复到了：做完这一步，发下一步。
fn job_reply(st: &mut State, seq: u64, res: Result<Reply>) {
    let Some(mut job) = st.job.clone().filter(|j| j.seq == seq) else {
        return;
    };
    let id = job.book.id.clone();
    let done = (|| -> Result<bool> {
        match job.step {
            Step::Catalog => {
                let r = res?;
                let chapters = if is_mp(&id) {
                    parse_mp_cover(&r)?
                } else {
                    parse_chapters(&r)?
                };
                let rd = st.saved.books.entry(id.clone()).or_default();
                rd.chapters = chapters;
                rd.at = rd.at.min(rd.chapters.len() - 1);
                let want = std::mem::take(&mut rd.want);
                let wanted = match find_chapter(&rd.chapters, &want) {
                    Some(i) if !want.is_empty() => {
                        set_chapter(rd, i, false);
                        true
                    }
                    _ => false,
                };
                save(st);
                qapp::changed(&toc_addr(&id));
                if job.keep {
                    // 下载：目录有了，取第一章还没有的。都有了就下完了。
                    match keep_uid(st, &id) {
                        Some(uid) => {
                            job.uid = uid;
                            job.step = Step::Text;
                        }
                        None => {
                            st.job = None;
                            keep_settled(st, &id);
                            return Ok(true);
                        }
                    }
                } else if is_mp(&id) || wanted {
                    enter_text(st, &mut job)?;
                } else {
                    job.step = Step::Progress;
                }
            }
            Step::Progress => {
                // 进度取不到不要紧：从这里记的位置读。
                if let Ok(r) = res {
                    apply_progress(st, &id, &r);
                }
                enter_text(st, &mut job)?;
            }
            Step::Text if is_mp(&id) => {
                let html = res?.text();
                let paras = proto::paragraphs(mp_text(&html)?);
                if paras.is_empty() {
                    bail!("这篇文章是空的。可能只有图。");
                }
                job_done(st, &job, &paras);
                return Ok(true);
            }
            Step::Text => {
                let html = res?.text();
                job.psvts = page_value(&html, "psvts").ok_or_else(|| {
                    anyhow!("阅读页里没有要的值。多半是登录过期了，或者微信读书改了网页。")
                })?;
                job.token = page_value(&html, "token").unwrap_or_default();
                job.names = vec!["e_0"];
                job.parts.clear();
                job.step = Step::Shard;
            }
            Step::Shard => {
                let p = res?.text().trim().to_string();
                let first = job.names.len() == 1;
                // 网文是纯文本的格式：问 e_0 回来一段 JSON，要换成 t_0、t_1。
                if first && p.starts_with('{') && p.contains("\"bookId\"") {
                    job.names = vec!["t_0", "t_1"];
                } else {
                    if p.is_empty() || p == "{}" {
                        bail!("这一章读不了。可能没买，或者登录过期了。");
                    }
                    if first {
                        job.names = vec!["e_0", "e_1", "e_3"];
                    }
                    job.parts.push(p);
                }
                if job.parts.len() == job.names.len() {
                    let refs: Vec<&str> = job.parts.iter().map(String::as_str).collect();
                    match proto::decode_shards(&refs) {
                        Some(body) => {
                            let paras = proto::paragraphs(&body);
                            if paras.is_empty() {
                                bail!("这一章是空的。");
                            }
                            job_done(st, &job, &paras);
                            return Ok(true);
                        }
                        None => {
                            let lens: Vec<usize> = job.parts.iter().map(String::len).collect();
                            host::log(&format!(
                                "正文解不出来（第 {} 次）：分片 {:?}，长度 {lens:?}",
                                job.attempt + 1,
                                job.names
                            ));
                            // 分片偶尔有一段对不上（11-28 真机上碰到过一次，重来就好）：整章重取一次。
                            if job.attempt > 0 {
                                bail!("这一章的正文解不出来。可能是微信读书改了网页。");
                            }
                            job.attempt += 1;
                            job.names = vec!["e_0"];
                            job.parts.clear();
                        }
                    }
                }
            }
        }
        Ok(false)
    })();
    match done {
        Ok(true) => {}
        Ok(false) => {
            st.job = Some(job);
            if let Err(e) = job_send(st) {
                job_fail(st, e);
            }
        }
        Err(e) => job_fail(st, e),
    }
}

/// 正文取到了：存下来，告诉系统阅读页变了。
fn job_done(st: &mut State, job: &Job, paras: &[String]) {
    let id = &job.book.id;
    let key = chapter_key(id, job.uid);
    let text = paras.join("\n");
    if host::data_write(&key, text.as_bytes()).is_err() {
        // 盘满了。下载的话停下来，读的话照常报错。
        let e = anyhow!("存不下了。这台设备上的地方满了。");
        st.job = Some(job.clone());
        return job_fail(st, e);
    }
    if !st.saved.cached.contains(&key) {
        if let Some(k) = st.saved.kept.get_mut(id) {
            k.bytes += text.len() as u64;
        }
    }
    st.saved.cached.retain(|k| k != &key);
    st.saved.cached.push(key);
    evict(st);
    save(st);
    if job.keep {
        st.job = None;
        if let Some(k) = st.saved.kept.get_mut(id) {
            k.stopped.clear();
        }
        // 阅读页的系统栏里有下到哪了。人在等的正好是这一章，也换上。
        qapp::changed(&reader_addr(id));
        keep_settled(st, id);
        return;
    }
    // 公众号不报进度：没有阅读页给的值。
    st.ticket = (!job.psvts.is_empty()).then(|| Ticket {
        book: id.clone(),
        uid: job.uid,
        psvts: job.psvts.clone(),
        token: job.token.clone(),
    });
    st.job = None;
    st.errors.remove(&format!("book:{id}"));
    st.last_report = 0;
    report(st, id, true);
    qapp::changed(&reader_addr(id));
    // 读的这一章取完了：下载在等着的话，接着下。
    keep_later(st, KEEP_GAP);
}

// ───────────────────────── 下载整本书（没网也能读） ─────────────────────────

/// 一本书的正文文件名的开头。
fn chapter_prefix(book: &str) -> String {
    format!("c-{}-", safe(book))
}

/// 正文多了删最旧的。下载的书的正文不算、不删。
fn evict(st: &mut State) {
    let kept: Vec<String> = st.saved.kept.keys().map(|id| chapter_prefix(id)).collect();
    let loose = |k: &String| !kept.iter().any(|p| k.starts_with(p.as_str()));
    let mut n = st.saved.cached.iter().filter(|k| loose(k)).count();
    while n > KEEP_CHAPTERS {
        let Some(i) = st.saved.cached.iter().position(&loose) else { break };
        let old = st.saved.cached.remove(i);
        let _ = host::data_delete(&old);
        n -= 1;
    }
}

/// 一本下载的书：(一共几章, 有正文的几章, 取不到的几章)。没下载是 None。
fn kept_count(st: &State, id: &str) -> Option<(usize, usize, usize)> {
    let k = st.saved.kept.get(id)?;
    let chapters = st.saved.books.get(id).map(|rd| rd.chapters.as_slice()).unwrap_or(&[]);
    let have = chapters
        .iter()
        .filter(|c| !k.skipped.contains(&c.uid) && st.saved.cached.contains(&chapter_key(id, c.uid)))
        .count();
    Some((chapters.len(), have, k.skipped.len()))
}

/// 这本书下完了：每一章有正文，或者取不到。
fn kept_done(st: &State, id: &str) -> bool {
    matches!(kept_count(st, id), Some((n, have, skip)) if n > 0 && have + skip >= n)
}

/// 下载的这本书里，下一章要取的。
fn keep_uid(st: &State, id: &str) -> Option<i64> {
    let k = st.saved.kept.get(id)?;
    let rd = st.saved.books.get(id)?;
    rd.chapters
        .iter()
        .find(|c| !k.skipped.contains(&c.uid) && !st.saved.cached.contains(&chapter_key(id, c.uid)))
        .map(|c| c.uid)
}

/// 过几秒接着下。没有要下的就不定。
fn keep_later(st: &State, secs: u64) {
    let any = st.saved.kept.iter().any(|(id, k)| !k.gave_up && !kept_done(st, id));
    if any {
        host::after(secs, "keep");
    }
}

/// 下载的一步做完了：下完了说一声，没下完过几秒取下一章。
fn keep_settled(st: &mut State, id: &str) {
    save(st);
    if kept_done(st, id) {
        qapp::changed("shelf");
        qapp::changed(&reader_addr(id));
    }
    keep_later(st, KEEP_GAP);
}

/// 取下一章。人在读的那一章优先：正在取它时不动。一次只下一本，照点下载的先后。
fn keep_next(st: &mut State) {
    if st.job.is_some() || !logged_in(st) {
        return;
    }
    if now() < st.cool_until {
        // 读书时微信读书说过太勤：下载都停下，等人点「接着下载」。
        for k in st.saved.kept.values_mut().filter(|k| !k.gave_up) {
            k.stopped = "太勤".into();
            k.gave_up = true;
        }
        save(st);
        return;
    }
    let next = st.saved.kept.iter().find_map(|(id, k)| {
        if k.gave_up || kept_done(st, id) {
            return None;
        }
        let has_catalog = st.saved.books.get(id).is_some_and(|rd| !rd.chapters.is_empty());
        match has_catalog {
            false => Some((id.clone(), None)),
            true => keep_uid(st, id).map(|u| (id.clone(), Some(u))),
        }
    });
    let Some((id, uid)) = next else { return };
    let Some(book) = book_of(st, &id) else {
        // 书架上没有这本书了：不再下它。
        st.saved.kept.remove(&id);
        evict(st);
        save(st);
        return keep_next(st);
    };
    st.pending.retain(|k, _| !k.starts_with("job:"));
    st.job_seq += 1;
    st.job = Some(Job {
        seq: st.job_seq,
        book,
        step: if uid.is_some() { Step::Text } else { Step::Catalog },
        uid: uid.unwrap_or(0),
        psvts: String::new(),
        token: String::new(),
        names: vec![],
        parts: vec![],
        attempt: 0,
        keep: true,
    });
    if let Err(e) = job_send(st) {
        job_fail(st, e);
    }
}

/// 下载的一步没做成。没网、太勤：停下，过一会儿再试。这一章取不到：跳过它。目录取不到：不再下这本。
fn keep_fail(st: &mut State, job: &Job, e: anyhow::Error) {
    let id = job.book.id.clone();
    let why = e.to_string();
    let Some(k) = st.saved.kept.get_mut(&id) else { return };
    if why == NO_NET {
        k.stopped = "没网".into();
        host::after(KEEP_RETRY, "keep");
    } else if why == TOO_FAST {
        // 不过一会儿再试：被停的账号再试只会停得更久。人点「接着下载」才接着。
        k.stopped = "太勤".into();
        k.gave_up = true;
    } else if why == EXPIRED || why == "还没登录" {
        k.stopped = "要登录".into();
    } else if job.step == Step::Catalog {
        k.stopped = "取不到目录".into();
        k.gave_up = true;
    } else if why.starts_with("存不下了") {
        k.stopped = "满了".into();
        k.gave_up = true;
    } else {
        k.skipped.push(job.uid);
        k.stopped.clear();
        host::log(&format!("下载时跳过一章：{why}"));
        return keep_settled(st, &id);
    }
    save(st);
    qapp::changed(&reader_addr(&id));
}

/// 阅读页交给系统的那一行：下到哪了。
fn keep_label(st: &State, id: &str) -> Option<(f32, String)> {
    let (n, have, skip) = kept_count(st, id)?;
    let k = &st.saved.kept[id];
    let value = if n == 0 { 0.0 } else { (have + skip) as f32 / n as f32 };
    let label = if n > 0 && have + skip >= n {
        if skip > 0 {
            format!("下载了 {have} 篇，{skip} 篇取不到")
        } else {
            format!("下载了 {have} 篇，没网也能读")
        }
    } else {
        let at = if n == 0 { String::new() } else { format!(" {have}/{n} 篇") };
        match k.stopped.as_str() {
            "" => format!("在下载{at}"),
            "没网" => format!("没网，停在{at}"),
            "太勤" => format!("微信读书说太勤，停在{at}"),
            "要登录" => format!("登录以后接着下{at}"),
            "满了" => format!("地方满了，停在{at}"),
            _ => format!("下载停了：{}", k.stopped),
        }
    };
    Some((value, label))
}

/// 上报进度要阅读页给的两个值。正文是从下载的文件读的，就没有这两个值：联网取一次阅读页。
/// 一章只取一次。没网就算了，不报。
fn ticket_fetch(st: &mut State, id: &str, uid: i64) {
    if is_mp(id) || st.ticket.as_ref().is_some_and(|t| t.book == id && t.uid == uid) {
        return;
    }
    let want = Some((id.to_string(), uid));
    if st.ticket_tried == want {
        return;
    }
    st.ticket_tried = want;
    let url = reader_url(id, uid);
    let _ = start(st, &format!("ticket:{uid}:{id}"), "GET", &url[BASE.len()..], None, &format!("{BASE}/"));
}

/// 阅读页回来了：记下两个值，报一次进度。
fn ticket_reply(st: &mut State, rest: &str, res: Result<Reply>) {
    let Some((uid, id)) = rest.split_once(':') else { return };
    let Ok(uid) = uid.parse::<i64>() else { return };
    let Ok(r) = res else { return };
    let html = r.text();
    let Some(psvts) = page_value(&html, "psvts") else { return };
    st.ticket = Some(Ticket {
        book: id.to_string(),
        uid,
        psvts,
        token: page_value(&html, "token").unwrap_or_default(),
    });
    st.last_report = 0;
    report(st, id, true);
}

/// 把进度报回去。不等结果。
fn report(st: &mut State, id: &str, first: bool) {
    let t = now();
    if !first && t - st.last_report < REPORT_SECS {
        return;
    }
    let Some(rd) = st.saved.books.get(id) else {
        return;
    };
    let Some(ch) = rd.chapters.get(rd.at) else {
        return;
    };
    // 这一章的正文是从存着的文件读的：没有阅读页给的值，报不了。
    let Some(tk) = st
        .ticket
        .as_ref()
        .filter(|k| k.book == id && k.uid == ch.uid)
    else {
        return;
    };
    let paras = chapter_paras(id, ch).unwrap_or_default();
    let (para, c) = if rd.offset > 0 {
        locate(&paras, rd.offset)
    } else {
        (rd.para, rd.ch)
    };
    let co = chars_before(&paras, para, c);
    let summary: String = paras
        .iter()
        .skip(para as usize)
        .flat_map(|p| p.chars())
        .skip(if (para as usize) < paras.len() { c as usize } else { 0 })
        .take(20)
        .collect();
    let pr = rd.pct as i64;
    let pc = proto::e(&t.to_string());
    let mut fields: Vec<(&str, String)> = vec![
        ("appId", proto::app_id(proto::UA)),
        ("b", proto::e(id)),
        ("c", proto::e(&ch.uid.to_string())),
        ("ci", ch.idx.to_string()),
        ("co", co.to_string()),
        ("sm", summary.clone()),
        ("pr", pr.to_string()),
        ("ct", t.to_string()),
        ("ps", tk.psvts.clone()),
        ("pc", pc.clone()),
    ];
    let mut body = json!({ "appId": fields[0].1, "b": fields[1].1, "c": fields[2].1, "ci": ch.idx, "co": co, "sm": summary, "pr": pr, "ct": t, "ps": tk.psvts, "pc": pc });
    if !first && st.last_report > 0 {
        // 只报真读了的时间。隔太久算人走开了。
        let rt = (t - st.last_report).min(120);
        let (ts, rn) = (t * 1000, random_u32() % 1000);
        let token = if tk.token.is_empty() {
            "3c5c8717f3daf09iop3423zafeqoi".to_string()
        } else {
            tk.token.clone()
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
    let referer = reader_url(id, ch.uid);
    fire(st, "read", "POST", "/web/book/read", Some(&body), &referer);
    st.last_report = t;
}

/// 长文字的控件报了位置：人往下看了一屏。
fn on_position(st: &mut State, page: &str, name: &str, at: (u32, u32), end: (u32, u32)) {
    let a = Address::local(page);
    if a.page != "reader" {
        return;
    }
    let Some(id) = a.get("book").map(str::to_string) else {
        return;
    };
    let Some(rd) = st.saved.books.get_mut(&id) else {
        return;
    };
    // 报的不是现在这一章：是换章以前的那一屏晚到了，不要。
    let Some(ch) = rd.chapters.get(rd.at).filter(|c| c.uid.to_string() == name).cloned() else {
        return;
    };
    let paras = chapter_paras(&id, &ch).unwrap_or_default();
    let total: usize = paras.iter().map(|p| p.chars().count()).sum();
    // 进度算到这一屏的末尾：屏上的字人都看到了。
    let pct = percent(rd.at, rd.chapters.len(), chars_before(&paras, end.0, end.1), total);
    let moved = pct != rd.pct;
    // 控件报什么就存什么：交页时原样写回去，控件就不重画。
    rd.para = at.0;
    rd.ch = at.1;
    rd.offset = 0;
    rd.end = false;
    rd.pct = pct;
    rd.when = now();
    st.saved.last = Some(id.clone());
    save(st);
    ticket_fetch(st, &id, ch.uid);
    report(st, &id, false);
    push_cards(st);
    // 页脚的百分比变了才说。电子纸刷一次很慢。
    if moved {
        qapp::changed(page);
    }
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

fn login_stop(st: &mut State) {
    st.login = LoginState::Idle;
    host::cancel("login");
    host::cancel("login_deadline");
}

/// 开始登录，或换一个新码。取登录的编号要联网，几秒钟：先报在等，真去取放在定时器里。
fn login_begin(st: &mut State) {
    login_stop(st);
    st.login = LoginState::Getting;
    host::after(0, "login_begin");
    qapp::changed("login");
}

/// 要一个登录的编号，画成二维码，开始问服务端扫了没有。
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
                _ => bail!("要不到登录的编号：{}。", brief(&r)),
            }
        }
    };
    let url = if skills {
        format!("{BASE}/web/confirm?uid={uid}")
    } else {
        format!("{BASE}/web/confirm?pf=2&uid={uid}")
    };
    let png = qr::png(&url, 8, 1)?;
    st.login = LoginState::Shown(Login {
        uid,
        skills,
        deadline: now() + LOGIN_SECS,
        png,
    });
    host::after(2, "login");
    // 过期单独记一个定时器：问服务端的那条线断了，到点也要告诉人。
    host::after(LOGIN_SECS as u64, "login_deadline");
    Ok(())
}

/// 到点了：问一次扫了没有。
fn login_poll(st: &mut State) {
    let LoginState::Shown(l) = st.login.clone() else {
        return;
    };
    host::log("登录：问服务端扫了没有");
    if now() > l.deadline {
        return login_expired(st);
    }
    // 这一次问出去没有回音（请求丢了）时，45 秒后自己再问。回音来了会把它改成更早的。
    host::after(45, "login");
    let cookie = cookie_header(st);
    if l.skills {
        // 最后那个参数网页版也带着，是空的。
        let url = format!(
            "{BASE}/api/auth/getLoginInfo?uid={}&otp=",
            proto::uri(&l.uid)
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

/// 二维码过期了：登录页换成说明和「换一个新码」。
fn login_expired(st: &mut State) {
    if !matches!(st.login, LoginState::Shown(_)) {
        return;
    }
    login_stop(st);
    st.login = LoginState::Expired;
    qapp::changed("login");
}

fn login_fail(st: &mut State, why: &str) {
    login_stop(st);
    st.login = LoginState::Failed(why.to_string());
    qapp::changed("login");
}

/// 把登录拿到的 token 换成网页的 cookie。服务端设的 cookie 在 take_cookies 里收了。
fn session_init(st: &mut State, vid: &str, access: &str, refresh: &str) {
    let vid_num: Value = vid.parse::<i64>().map(|n| json!(n)).unwrap_or(json!(vid));
    let _ = send(
        st,
        "POST",
        "/web/login/session/init",
        Some(&json!({ "vid": vid_num, "pf": 0, "skey": access, "rt": refresh })),
        &format!("{BASE}/"),
    );
}

fn login_done(st: &mut State, vid: &str, access: &str, refresh: &str) {
    // 服务端设了的 cookie 说了算（session/init 设的）。没设的才自己拼。
    let c = &mut st.saved.cookies;
    c.entry("wr_vid".into()).or_insert_with(|| vid.to_string());
    c.entry("wr_skey".into()).or_insert_with(|| access.to_string());
    if !refresh.is_empty() {
        c.entry("wr_rt".into()).or_insert_with(|| proto::uri(refresh));
    }
    c.entry("wr_ql".into()).or_insert_with(|| "0".into());
    st.saved.skey_at = now();
    login_stop(st);
    save(st);
    push_cards(st);
    // 书架不等：书架那一页先报在等，取到了再变。
    let _ = shelf_begin(st);
    qapp::changed("login");
    qapp::go("shelf");
}

/// 问服务端的那一次回来了。
fn login_reply(st: &mut State, result: Result<Reply>) {
    let LoginState::Shown(l) = st.login.clone() else {
        return;
    };
    let again = |secs: u64| host::after(secs, "login");
    let r = match result {
        Ok(r) => r,
        // 服务端攥着请求等人扫，等不到就超时：接着问。断网也是接着问。
        Err(_) => {
            // 错里带着地址，地址里有登录的编号：不记。
            host::log("登录：这一次没等到，接着问");
            return again(1);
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
                return login_fail(st, "登录回来的东西不全。再试一次。");
            }
            // 把 token 换成网页的 cookie（docs/weread-research.md 1.2 第 5 步）。原来只是自己拼 cookie，
            // 续期总是回 -12013，过几个小时就要重新扫码（11-29 真机）。换不成就照旧用自己拼的。
            let (access, refresh) = (access.to_string(), refresh.to_string());
            session_init(st, &vid, &access, &refresh);
            return login_done(st, &vid, &access, &refresh);
        }
        match v["logicCode"].as_str().unwrap_or("") {
            "LOGIN_TIMEOUT" => login_expired(st),
            _ => again(2),
        }
        return;
    }
    // 老的那套：扫了、确认了，回来的东西里有 vid、skey、code。
    let has = |k: &str| !v[k].is_null() && v[k].as_str() != Some("");
    if !(has("vid") && has("skey") && has("code")) {
        return again(1);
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
            Value::Null => bail!("登录没成：{}。", brief(&r)),
            other => other.to_string(),
        };
        let access = w["accessToken"]
            .as_str()
            .ok_or_else(|| anyhow!("登录没成：{}。", brief(&r)))?
            .to_string();
        let refresh = w["refreshToken"].as_str().unwrap_or("").to_string();
        session_init(st, &vid, &access, &refresh);
        Ok((vid, access, refresh))
    })();
    match done {
        Ok((vid, access, refresh)) => login_done(st, &vid, &access, &refresh),
        Err(e) => login_fail(st, &e.to_string()),
    }
}

/// 退出登录：登录、书架、读到哪、存着的正文和封面都删掉。
fn logout(st: &mut State) {
    login_stop(st);
    drop_session(st);
    st.saved.shelf.clear();
    st.saved.shelf_at = 0;
    st.saved.others.clear();
    st.saved.books.clear();
    st.saved.last = None;
    for k in std::mem::take(&mut st.saved.cached) {
        let _ = host::data_delete(&k);
    }
    st.saved.kept.clear();
    st.ticket_tried = None;
    for k in std::mem::take(&mut st.covers) {
        let _ = host::data_delete(&k);
    }
    st.pending.clear();
    st.job = None;
    st.ticket = None;
    st.errors.clear();
    st.shelf_busy = false;
    st.shelf_fresh = 0;
    st.search = Search::default();
    st.search_wait = None;
    st.peek = None;
    save(st);
}

// ───────────────────────── 页 ─────────────────────────

/// 没登录的人来到要登录的页：一句话，一个去登录的按钮。
fn signed_out(title: &str) -> Page {
    Page::new(
        "",
        title,
        Node::col(vec![
            Node::text("还没登录微信读书").size(Size::Large).bold(),
            Node::text("用手机上的微信扫一个码。书架和读到哪里会跟过来。").tone(Tone::Soft),
            Node::fill(),
            Node::link("扫码登录", "login").primary(),
        ]),
    )
    .with_spoken("微信读书还没登录。用手机上的微信扫码登录。")
}

const LOGIN_TITLE: &str = "登录微信读书";

fn login_page(st: &mut State) -> Page {
    if logged_in(st) {
        return Page::new(
            "",
            LOGIN_TITLE,
            Node::col(vec![
                Node::text("已经登录了").size(Size::Large).bold(),
                Node::fill(),
                Node::link("去书架", "shelf").primary(),
            ]),
        )
        .with_spoken("微信读书已经登录了。");
    }
    let new_code = || Node::action("换一个新码", "weread.login", json!({}));
    match st.login.clone() {
        LoginState::Idle => {
            // 人来到登录页就是要登录：现在就去取码。
            st.login = LoginState::Getting;
            host::after(0, "login_begin");
            Page::waiting(LOGIN_TITLE, "在取二维码。几秒钟。")
        }
        LoginState::Getting => Page::waiting(LOGIN_TITLE, "在取二维码。几秒钟。"),
        LoginState::Failed(why) => {
            st.login = LoginState::Idle;
            Page::failed(LOGIN_TITLE, format!("没登录成\n{why}"))
        }
        LoginState::Expired => Page::new(
            "",
            LOGIN_TITLE,
            Node::col(vec![
                Node::text("这个码过期了").size(Size::Large).bold(),
                Node::text("一个码 5 分钟里有效。换一个新码再扫。").tone(Tone::Soft),
                Node::fill(),
                new_code().primary(),
            ]),
        )
        .with_spoken("二维码过期了。换一个新码再扫。"),
        LoginState::Shown(l) => Page::new(
            "",
            LOGIN_TITLE,
            Node::col(vec![
                Node::row(vec![
                    Node::fill(),
                    Node::text("用手机上的微信扫这个码").size(Size::Large).bold(),
                    Node::fill(),
                ]),
                Node::image_bytes("image/png", &l.png, "登录微信读书的二维码").size(Size::Huge),
                Node::text("扫了以后，在手机上点确认，这里就登录好了。"),
                Node::text("这个码 5 分钟里有效。").tone(Tone::Soft),
                Node::fill(),
                new_code(),
            ]),
        )
        .with_spoken("请用手机上的微信扫屏上的二维码，然后在手机上点确认。"),
    }
}

/// 书架上一本书旁边的短字。
fn shelf_note(st: &State, b: &Book) -> String {
    let note = read_state(st, b);
    if kept_done(st, &b.id) {
        format!("{note} · 已下载")
    } else if st.saved.kept.contains_key(&b.id) {
        format!("{note} · 在下载")
    } else {
        note
    }
}

fn read_state(st: &State, b: &Book) -> String {
    let p = pct_of(st, b);
    if p >= 100 {
        "读完了".into()
    } else if st.saved.last.as_deref() == Some(b.id.as_str()) {
        format!("在读 · {p}%")
    } else if p == 0 {
        "还没读".into()
    } else {
        format!("{p}%")
    }
}

fn shelf_page(st: &mut State) -> Page {
    if !logged_in(st) {
        return signed_out("书架");
    }
    if st.saved.shelf_at == 0 {
        if let Some(e) = st.errors.remove("shelf") {
            return Page::failed("书架", format!("没取到书架\n{e}"));
        }
        return match shelf_begin(st) {
            Ok(()) => Page::waiting("书架", "在取书架。几秒钟。"),
            Err(e) => Page::failed("书架", format!("没取到书架\n{e}")),
        };
    }
    st.errors.remove("shelf");
    // 存着的书架先交出去。隔久了在后面再取一次，变了再说。
    if now() - st.shelf_fresh > SHELF_SECS {
        let _ = shelf_begin(st);
    }
    covers_next(st);
    let entries: Vec<Entry> = st
        .saved
        .shelf
        .iter()
        .map(|b| {
            let mut e = Entry::new(b.title.clone())
                .note(shelf_note(st, b))
                .mark(st.saved.last.as_deref() == Some(b.id.as_str()))
                .go(reader_addr(&b.id));
            let cover = cover_key(&b.id);
            if st.covers.contains(&cover) {
                e = e.image(cover);
            }
            e
        })
        .collect();
    let n = entries.len();
    let spoken = match st.saved.shelf.first() {
        Some(b) => format!("书架上有 {n} 本书。第一本是《{}》。", b.title),
        None => "书架上还没有书。".to_string(),
    };
    let list = Node::covers(entries).empty("书架上还没有书。").unit("本");
    Page::new("", "书架", Node::col(vec![list, Node::link("搜索书", "search")])).with_spoken(spoken)
}

/// 「第 6 篇」。
fn nth(at: usize) -> String {
    format!("第 {} 篇", at + 1)
}

fn reader_page(st: &mut State, a: &Address) -> Page {
    let id = a.get("book").unwrap_or("").to_string();
    if !logged_in(st) {
        return signed_out("微信读书").with_parent("shelf");
    }
    let Some(book) = book_of(st, &id) else {
        return Page::failed("微信读书", "没有这本书\n书架上没有这本书。回书架看一下，或者搜索这本书。").with_parent("shelf");
    };
    let err_key = format!("book:{id}");
    let ready = st.saved.books.get(&id).and_then(|rd| {
        let ch = rd.chapters.get(rd.at)?;
        Some((rd.clone(), ch.clone(), chapter_paras(&id, ch)?))
    });
    let Some((rd, ch, paras)) = ready else {
        // 这一章的字还没取到。
        if let Some(e) = st.errors.remove(&err_key) {
            return Page::failed(&book.title, format!("没取到这本书\n{e}")).with_parent("shelf");
        }
        // 正在下载的那一步不算：它取的是别的章。读的这一章先取，下载等它。
        let busy = st.job.as_ref().is_some_and(|j| j.book.id == id && !j.keep);
        if !busy {
            if let Err(e) = job_begin(st, book.clone()) {
                return Page::failed(&book.title, format!("没取到这本书\n{e}")).with_parent("shelf");
            }
        }
        let text = if is_mp(&id) {
            format!("在取「{}」最新的一篇。要等二十秒左右。", book.title)
        } else {
            format!("在取《{}》。第一次打开要联网，几秒钟。", book.title)
        };
        return Page::waiting(&book.title, text).with_parent("shelf");
    };
    st.errors.remove(&err_key);
    let n = rd.chapters.len();
    let (para, c) = if rd.end {
        // 从后一章往前翻过来的：位置写成比最后一段大一，控件就显示最后一屏。
        (paras.len() as u32, 0)
    } else if rd.offset > 0 {
        locate(&paras, rd.offset)
    } else {
        (rd.para, rd.ch)
    };
    let turn = |to: &str| Do::call("weread.chapter", json!({ "book": id, "to": to }));
    let text = Node::long_text(ch.uid.to_string(), paras, para, c)
        .titled(ch.title.clone())
        .edges(
            (rd.at > 0).then(|| turn("prev")),
            (rd.at + 1 < n).then(|| turn("next")),
        );
    let foot = Node::row(vec![
        Node::text(ch.title.clone()).size(Size::Small).tone(Tone::Soft),
        Node::fill(),
        Node::text(format!("{}%", rd.pct)).size(Size::Small).tone(Tone::Soft),
    ]);
    let mut hand = vec![
        Node::link("目录", toc_addr(&id)),
        Node::progress(rd.pct as f32 / 100.0).label(format!("{}，共 {n} 篇", nth(rd.at))),
    ];
    // 下载整本书：下完了没网也能读。公众号的文章不下。
    match keep_label(st, &id) {
        Some((value, label)) => {
            hand.push(Node::progress(value).label(label));
            if st.saved.kept.get(&id).is_some_and(|k| k.gave_up) {
                hand.push(Node::action("接着下载", "weread.download", json!({ "book": id })));
            }
            hand.push(Node::action("删除下载", "weread.undownload", json!({ "book": id })));
        }
        None if !is_mp(&id) => hand.push(Node::action("下载整本书", "weread.download", json!({ "book": id }))),
        None => {}
    }
    Page::new("", &book.title, Node::col(vec![text, foot]).gap(Gap::None))
        .with_parent("shelf")
        .bare()
        .hand(hand)
        .with_spoken(format!("《{}》，{}，读了 {}%。", book.title, ch.title, rd.pct))
}

fn toc_page(st: &mut State, a: &Address) -> Page {
    let id = a.get("book").unwrap_or("").to_string();
    let parent = reader_addr(&id);
    if !logged_in(st) {
        return signed_out("目录").with_parent(parent);
    }
    let Some(book) = book_of(st, &id) else {
        return Page::failed("目录", "没有这本书\n书架上没有这本书。回书架看一下，或者搜索这本书。").with_parent("shelf");
    };
    let rd = st.saved.books.get(&id).cloned().unwrap_or_default();
    let n = rd.chapters.len();
    let entries: Vec<Entry> = rd
        .chapters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let e = Entry::new(c.title.clone())
                .mark(i == rd.at)
                .call("weread.chapter", json!({ "book": id, "to": c.uid.to_string() }));
            if i == rd.at {
                e.note("在读")
            } else {
                e
            }
        })
        .collect();
    let about = if book.author.is_empty() {
        format!("{n} 篇")
    } else {
        format!("{} · {n} 篇", book.author)
    };
    Page::new(
        "",
        "目录",
        Node::col(vec![
            Node::row(vec![
                Node::text(book.title.clone()).size(Size::Large).bold(),
                Node::fill(),
                Node::text(about).size(Size::Small).tone(Tone::Soft),
            ]),
            Node::list(entries).empty("这本书的目录还没取到。先打开这本书。").unit("篇"),
        ]),
    )
    .with_parent(parent)
    .with_spoken(format!("《{}》的目录，一共 {n} 篇。", book.title))
}

/// 搜索的页：一个输入框，一个按钮。键盘是系统的。按钮调能力时，系统把输入框的值当参数 `q` 带过去。
fn search_page() -> Page {
    Page::new(
        "",
        "搜索书",
        Node::col(vec![
            Node::input("q").label("书名或作者").hint("拼音或英文，例如 xiaowangzi"),
            Node::text("键盘只有字母、数字和符号，不能打中文。书名和作者写拼音，或者写英文。").tone(Tone::Soft),
            Node::action("搜索", "weread.search", json!({})).primary(),
        ]),
    )
    .with_parent("shelf")
    .with_spoken("写上书名或作者的拼音，再点搜索。")
}

const FOUND_TITLE: &str = "搜到的书";

/// 搜到的书：一本一条，点了去这本书的介绍页。
/// 参数 `from` 是人已经看到了几本：手里的不比它多、后面还有时，再取 20 本。不写是 0。
fn found_page(st: &mut State, a: &Address) -> Page {
    let q = a.get("q").unwrap_or("").trim().to_string();
    if q.is_empty() {
        return Page::failed(FOUND_TITLE, "没有要搜的字\n回上一层，写上书名或作者再搜。").with_parent("search");
    }
    let seen = a.get("from").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let have = st.search.q == q;
    if !have || (st.search.books.len() <= seen && st.search.more) {
        // 还没搜，或者人要看后面的。
        if let Some(e) = st.errors.remove(&format!("found:{q}")) {
            return Page::failed(FOUND_TITLE, format!("没搜成\n{e}")).with_parent("search");
        }
        if !st.search_wait.as_ref().is_some_and(|w| w.q == q) {
            let from = if have { st.search.books.len() } else { 0 };
            if let Err(e) = search_begin(st, &q, from, &a.tail()) {
                return Page::failed(FOUND_TITLE, format!("没搜成\n{e}")).with_parent("search");
            }
        }
        return Page::waiting(FOUND_TITLE, format!("在搜「{q}」。几秒钟。")).with_parent("search");
    }
    st.errors.remove(&format!("found:{q}"));
    let s = &st.search;
    let entries: Vec<Entry> = s
        .books
        .iter()
        .map(|b| {
            let mut e = Entry::new(b.title.clone()).go(book_addr(&b.id, Some(&q)));
            if !b.author.is_empty() {
                e = e.sub(b.author.clone());
            }
            match rating_note(b) {
                Some(n) => e.note(n),
                None => e,
            }
        })
        .collect();
    let n = entries.len();
    let mut items = vec![
        Node::row(vec![
            Node::text(format!("「{q}」")).size(Size::Large).bold(),
            Node::fill(),
            Node::text(format!("一共 {} 本", s.total)).size(Size::Small).tone(Tone::Soft),
        ]),
        Node::list(entries).empty("没有搜到书。换几个字再搜。").unit("本"),
    ];
    if s.more {
        let next = Address::new("found").with("q", &q).with("from", n).tail();
        items.push(Node::link(&format!("再取 {SEARCH_COUNT} 本"), next));
    }
    let spoken = match s.books.first() {
        Some(b) => format!("搜「{q}」，一共 {} 本，这里有 {n} 本。第一本是《{}》。", s.total, b.title),
        None => format!("没有搜到「{q}」。"),
    };
    Page::new("", FOUND_TITLE, Node::col(items)).with_parent("search").with_spoken(spoken)
}

const BOOK_TITLE: &str = "书的介绍";

/// 一本书的介绍：封面、书名、作者、推荐值、出版社、简介，和「开始读」。
/// 内容是最近一次搜索的结果。结果不在了（重启过）时，只有书名和作者。
fn book_page(st: &mut State, a: &Address) -> Page {
    let id = a.get("id").unwrap_or("").to_string();
    let parent = match a.get("q").filter(|q| !q.is_empty()) {
        Some(q) => found_addr(q),
        None => "shelf".to_string(),
    };
    let found = st.search.books.iter().find(|b| b.id == id).cloned().or_else(|| {
        book_of(st, &id).map(|b| Found { id: b.id, title: b.title, author: b.author, cover: b.cover, ..Default::default() })
    });
    let Some(b) = found else {
        return Page::failed(BOOK_TITLE, "没有这本书的介绍\n回上一层，再搜索一次。").with_parent(parent);
    };
    let alt = format!("《{}》的封面", b.title);
    let key = cover_key(&id);
    let image = if st.covers.contains(&key) {
        Some(Node::image_file(key, alt))
    } else if let Some(jpeg) = st.peek.as_ref().filter(|p| p.id == id).and_then(|p| p.jpeg.as_ref()) {
        Some(Node::image_bytes("image/jpeg", jpeg, alt))
    } else {
        // 封面还没有：现在去取，取到了说这一页变了。
        if !b.cover.is_empty() && !st.cover_failed.contains(&id) {
            st.peek = Some(Peek { id: id.clone(), url: b.cover.clone(), addr: a.tail(), jpeg: None });
            covers_next(st);
        }
        None
    };
    let mut about = vec![Node::text(b.title.clone()).size(Size::Large).bold()];
    let mut spoken = format!("《{}》", b.title);
    if !b.author.is_empty() {
        about.push(Node::text(b.author.clone()));
        spoken.push_str(&format!("，作者{}", b.author));
    }
    if !b.translator.is_empty() {
        about.push(Node::text(format!("{} 译", b.translator)));
    }
    if let Some(r) = rating_note(&b) {
        about.push(Node::text(format!("推荐值 {r}")));
        spoken.push_str(&format!("，推荐值 {r}"));
    }
    if !b.publisher.is_empty() {
        about.push(Node::text(b.publisher.clone()).size(Size::Small).tone(Tone::Soft));
    }
    spoken.push('。');
    let mut items: Vec<Node> = image.into_iter().collect();
    items.extend(about);
    let intro: Vec<String> = b.intro.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    if intro.is_empty() {
        items.push(Node::fill());
    } else {
        // 简介可能比一屏长：交给长文字的控件，放不下归它。
        items.push(Node::long_text(format!("intro-{id}"), intro, 0, 0));
    }
    if logged_in(st) {
        items.push(Node::action("开始读", "weread.open", json!({ "book": id })).primary());
    } else {
        items.push(Node::text("登录以后才能读这本书。").tone(Tone::Soft));
        items.push(Node::link("扫码登录", "login").primary());
    }
    Page::new("", BOOK_TITLE, Node::col(items)).with_parent(parent).with_spoken(spoken)
}

// ───────────────────────── 家上的两张常驻卡 ─────────────────────────

/// 从 1970-01-01 起的第几天，换成月和日。
fn month_day(days: i64) -> (i64, i64) {
    let z = days + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (m, d)
}

/// 上次读的时间：「今天 22:40」「昨天 22:40」「11月20日」。`off` 是时区偏移的秒数。
fn when_text(t: i64, now: i64, off: i64) -> String {
    let (local, today) = (t + off, (now + off).div_euclid(86_400));
    let day = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let clock = format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60);
    match today - day {
        0 => format!("今天 {clock}"),
        1 => format!("昨天 {clock}"),
        _ => {
            let (m, d) = month_day(day);
            format!("{m}月{d}日")
        }
    }
}

/// 家上一本书旁边的短字。
fn read_note(pct: u8) -> String {
    match pct {
        0 => "还没读".into(),
        100.. => "读完了".into(),
        p => format!("读了 {p}%"),
    }
}

/// 记号 `now` 的卡：没登录，或书架和接着读的那一本。字段的名字是和产品配置的合同。
fn card_now(st: &State) -> Card {
    if !logged_in(st) {
        return Card::text(
            "登录以后，书架在这里。",
            "微信读书还没登录。用手机上的微信扫码登录。",
        )
        .with_title("微信读书")
        .with_ref("now")
        .pinned()
        .with_field("signed_out", "1");
    }
    let count = st.saved.shelf.len();
    let shelf = format!("书架 · {count} 本");
    let fill = |c: Card| {
        c.with_ref("now")
            .pinned()
            .with_field("signed_in", "1")
            .with_field("count", count.to_string())
            .with_field("shelf", shelf.clone())
    };
    let Some(b) = current(st) else {
        return fill(
            Card::text(shelf.clone(), format!("微信读书登录了。书架上有 {count} 本书。"))
                .with_title("微信读书"),
        );
    };
    let rd = st.saved.books.get(&b.id);
    let pct = pct_of(st, &b);
    let pct_text = format!("读了 {pct}%");
    let chapter = rd
        .and_then(|rd| Some(format!("{} · {}", nth(rd.at), rd.chapters.get(rd.at)?.title)));
    let when = rd.map_or(b.read_at, |rd| rd.when.max(b.read_at));
    let spoken = match rd.and_then(|rd| rd.chapters.get(rd.at)) {
        Some(ch) => format!("上次读到《{}》的{}，读了 {pct}%。", b.title, ch.title),
        None => format!("上次读的是《{}》，读了 {pct}%。", b.title),
    };
    let cover = Some(cover_key(&b.id))
        .filter(|k| st.covers.contains(k))
        .and_then(|k| host::data_read(&k));
    let card = match cover {
        Some(jpeg) => Card::image(b.title.clone(), "image/jpeg", &jpeg, Some(pct_text.clone()), spoken),
        None => {
            let lines: Vec<&str> = [Some(b.title.as_str()), chapter.as_deref(), Some(pct_text.as_str())]
                .into_iter()
                .flatten()
                .collect();
            Card::text(lines.join("\n"), spoken).with_title("接着读")
        }
    };
    let mut card = fill(card)
        .with_field("has_book", "1")
        .with_field("title", b.title.clone())
        .with_field("pct", pct.to_string())
        .with_field("pct_text", pct_text)
        .with_field("go", format!("{APP}/{}", reader_addr(&b.id)));
    if !b.author.is_empty() {
        card = card.with_field("author", b.author.clone());
    }
    if let Some(c) = chapter {
        card = card.with_field("chapter", c);
    }
    // 一天以内的秒数不是真的时间（旧数据迁过来的记号）。
    if when > 86_400 {
        let (t, off) = host::now();
        card = card.with_field("when", when_text(when, t, off as i64));
    }
    card
}

/// 记号 `recent` 的卡：最近读的另外几本，不含 `now` 那一本。
fn card_recent(st: &State) -> Card {
    let skip = current(st).map(|b| b.id);
    let mut books: Vec<&Book> = if logged_in(st) {
        st.saved.shelf.iter().filter(|b| Some(&b.id) != skip.as_ref()).collect()
    } else {
        vec![]
    };
    let at = |b: &Book| st.saved.books.get(&b.id).map_or(b.read_at, |rd| rd.when.max(b.read_at));
    books.sort_by_key(|b| std::cmp::Reverse(at(b)));
    books.truncate(RECENT_MAX);
    let items: Vec<ListItem> = books
        .iter()
        .map(|b| {
            let it = ListItem::new(b.title.clone()).badge(read_note(pct_of(st, b)));
            if b.author.is_empty() {
                it
            } else {
                it.secondary(b.author.clone())
            }
        })
        .collect();
    let spoken = if books.is_empty() {
        "最近没有读别的书。".to_string()
    } else {
        let names: Vec<String> = books.iter().map(|b| format!("《{}》", b.title)).collect();
        format!("最近的书还有{}。", names.join("、"))
    };
    let mut card = Card::list("最近的书", items, spoken)
        .with_ref("recent")
        .pinned()
        .with_field("n", books.len().to_string());
    for (i, b) in books.iter().enumerate() {
        let k = i + 1;
        card = card
            .with_field(format!("r{k}_title"), b.title.clone())
            .with_field(format!("r{k}_note"), read_note(pct_of(st, b)))
            .with_field(format!("r{k}_go"), format!("{APP}/{}", reader_addr(&b.id)));
        if !b.author.is_empty() {
            card = card.with_field(format!("r{k}_author"), b.author.clone());
        }
    }
    card
}

/// 推家上的两张卡。内容和上次推的一样就不推。
/// 「上次读的时间」不算在内容里：只有它变了时不推，省得读每一屏都推一次。
fn push_cards(st: &mut State) {
    let (now_card, recent) = (card_now(st), card_recent(st));
    let mut fields = now_card.fields.clone();
    fields.remove("when");
    let image = matches!(now_card.body, CardBody::Image { .. });
    let sig = format!("{fields:?}{image}{:?}", recent.fields);
    if sig == st.card_sig {
        return;
    }
    st.card_sig = sig;
    host::push(now_card);
    host::push(recent);
}

// ───────────────────────── 事件 ─────────────────────────

/// 系统转来的事。用原始的 JSON：联网的结果里有响应头，qapp 的 `Event` 不带。
fn on_event(v: &Value) {
    let tag = v["tag"].as_str().unwrap_or("");
    with(|st| {
        match v["kind"].as_str() {
            Some("timer") if tag == "login" => login_poll(st),
            Some("timer") if tag == "login_begin" => {
                if matches!(st.login, LoginState::Getting) {
                    if let Err(e) = login_start(st) {
                        login_fail(st, &e.to_string());
                    }
                    qapp::changed("login");
                }
            }
            Some("timer") if tag == "login_deadline" => login_expired(st),
            Some("timer") if tag == "keep" => keep_next(st),
            Some("http") => on_http(st, tag, Reply::parse(v)),
            Some("position") => {
                if let Event::Position { page, name, para, ch, end_para, end_ch } = Event::parse(v) {
                    on_position(st, &page, &name, (para, ch), (end_para, end_ch));
                }
            }
            _ => {}
        }
        // 登录、书架、封面变了，家上的卡跟着变。
        push_cards(st);
    });
}

// ───────────────────────── 能力 ─────────────────────────

struct ShelfCap;
impl Capability for ShelfCap {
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
                bail!("微信读书还没登录。在微信读书的登录页上用微信扫码。");
            }
            fetch_shelf(st)?;
            push_cards(st);
            let items: Vec<ListItem> = st
                .saved
                .shelf
                .iter()
                .take(8)
                .map(|b| ListItem::new(b.title.clone()).secondary(b.author.clone()))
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
                "书架上还没有书。".to_string()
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
            "打开微信读书书架上的一本书接着读，或打开刚搜到的一本书",
            json!({ "type": "object", "properties": {
                "book": { "type": "string", "description": "书架上的书：编号、书名，或者书名里的几个字。刚搜到的书：编号。不写就是上次读的那本" },
                "chapter": { "type": "string", "description": "去哪一章：章的编号，或者章名里的几个字。不写就接着上次的地方" }
            } }),
        )
        .risk(Risk::Remote)
        .preview("打开微信读书里的{book|上次读的书}")
        .intent("接着 读")
        .intent("继续 读书")
        .intent("读 {book:text}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let want = args["book"]
            .as_str()
            .unwrap_or("")
            .trim()
            .trim_matches(['《', '》'])
            .to_string();
        let chapter = args["chapter"].as_str().unwrap_or("").trim().to_string();
        with(|st| {
            if !logged_in(st) {
                bail!("微信读书还没登录。");
            }
            let book = if want.is_empty() {
                current(st).or_else(|| st.saved.shelf.first().cloned())
            } else if let Some(b) = book_of(st, &want).or_else(|| adopt(st, &want)) {
                // 编号对上了：书架上的，从搜索打开过的，或刚搜到的。
                Some(b)
            } else {
                if st.saved.shelf.is_empty() {
                    fetch_shelf(st)?;
                }
                let shelf = &st.saved.shelf;
                shelf
                    .iter()
                    .find(|b| b.id == want)
                    .or_else(|| shelf.iter().find(|b| b.title == want))
                    .or_else(|| shelf.iter().find(|b| b.title.contains(&want)))
                    .cloned()
            };
            let Some(book) = book else {
                bail!("书架上没有这本书。")
            };
            let rd = st.saved.books.entry(book.id.clone()).or_default();
            let has_catalog = !rd.chapters.is_empty();
            if !chapter.is_empty() {
                if !has_catalog {
                    // 目录还没取到：先记着，取到了再去。
                    rd.want = chapter;
                } else if let Some(i) = find_chapter(&rd.chapters, &chapter) {
                    set_chapter(rd, i, false);
                } else {
                    bail!("《{}》里没有这一章。", book.title);
                }
                save(st);
            } else if has_catalog && !is_mp(&book.id) {
                // 别的设备上读得更靠后：问一下，跟过去。不等。
                let path = format!(
                    "/web/book/getProgress?bookId={}&_={}",
                    proto::uri(&book.id),
                    now() * 1000
                );
                let referer = format!("{BASE}/web/reader/{}", proto::e(&book.id));
                let _ = start(st, &format!("progress:{}", book.id), "GET", &path, None, &referer);
            }
            qapp::go(&reader_addr(&book.id));
            Ok(Outcome::silent(
                json!({ "book": book.title, "id": book.id }),
                format!("打开了《{}》", book.title),
                Effect::None,
            ))
        })
    }
}

struct SearchCap;
impl Capability for SearchCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.search",
            "在微信读书里搜索书，去搜到的书那一页",
            json!({ "type": "object", "required": ["q"], "properties": {
                "q": { "type": "string", "description": "书名或作者。可以写拼音" }
            } }),
        )
        .risk(Risk::Remote)
        .preview("在微信读书里搜索「{q}」")
        .intent("搜索 书 {q:text}")
        .intent("微信读书 搜索 {q:text}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let q = args["q"].as_str().unwrap_or("").trim().to_string();
        if q.is_empty() {
            bail!("还没有写要搜的字。写上书名或作者再搜。");
        }
        // 联网在「搜到的书」那一页做：那一页先报在等。
        qapp::go(&found_addr(&q));
        Ok(Outcome::silent(json!({ "q": q }), format!("在微信读书里搜索「{q}」"), Effect::None))
    }
}

struct ChapterCap;
impl Capability for ChapterCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.chapter",
            "微信读书里换到一本书的另一章",
            json!({ "type": "object", "required": ["book", "to"], "properties": {
                "book": { "type": "string", "description": "书的编号" },
                "to": { "type": "string", "description": "next 是下一章，prev 是上一章，别的是章的编号" }
            } }),
        )
        .risk(Risk::Local)
        .preview("微信读书换一章")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let id = args["book"].as_str().unwrap_or("").to_string();
        let to = match &args["to"] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        with(|st| {
            let Some(rd) = st.saved.books.get_mut(&id).filter(|rd| !rd.chapters.is_empty()) else {
                bail!("这本书还没打开过。")
            };
            let n = rd.chapters.len();
            let (i, end) = match to.as_str() {
                "next" if rd.at + 1 < n => (rd.at + 1, false),
                "next" => bail!("已经是最后一章了。"),
                // 往前翻到上一章：人要看到它的最后一屏。
                "prev" if rd.at > 0 => (rd.at - 1, true),
                "prev" => bail!("已经是第一章了。"),
                uid => match rd.chapters.iter().position(|c| c.uid.to_string() == uid) {
                    Some(i) => (i, false),
                    None => bail!("这本书里没有这一章。"),
                },
            };
            set_chapter(rd, i, end);
            let title = rd.chapters[i].title.clone();
            save(st);
            push_cards(st);
            qapp::changed(&toc_addr(&id));
            qapp::go(&reader_addr(&id));
            Ok(Outcome::silent(
                json!({ "chapter": title }),
                format!("换到了「{title}」"),
                Effect::None,
            ))
        })
    }
}

/// 能力里的 `book`：书的编号，或书架上一本书完整的书名。
fn book_arg(st: &State, args: &Value) -> Result<Book> {
    let want = args["book"].as_str().unwrap_or("").trim().trim_matches(['《', '》']).to_string();
    book_of(st, &want)
        .or_else(|| st.saved.shelf.iter().find(|b| b.title == want).cloned())
        .ok_or_else(|| anyhow!("书架上没有这本书。"))
}

struct DownloadCap;
impl Capability for DownloadCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.download",
            "把微信读书里的一本书整本下载到这台设备上，没网也能读",
            json!({ "type": "object", "required": ["book"], "properties": {
                "book": { "type": "string", "description": "书的编号，或书架上完整的书名" }
            } }),
        )
        .risk(Risk::Remote)
        .preview("把《{book}》下载到这台设备上")
        .intent("下载 {book:text}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        with(|st| {
            if !logged_in(st) {
                bail!("微信读书还没登录。");
            }
            let book = book_arg(st, &args)?;
            if is_mp(&book.id) {
                bail!("公众号的文章不能下载。");
            }
            let used: u64 = st.saved.kept.values().map(|k| k.bytes).sum();
            if !st.saved.kept.contains_key(&book.id) && used >= KEEP_BYTES {
                bail!("这台设备上下载的书太多了。先删掉一本书的下载。");
            }
            // 停了的（太勤、目录取不到、满了）：人再点一次，从停下的地方接着下。
            let k = st.saved.kept.entry(book.id.clone()).or_default();
            k.gave_up = false;
            k.stopped.clear();
            save(st);
            keep_next(st);
            qapp::changed(&reader_addr(&book.id));
            qapp::changed("shelf");
            Ok(Outcome::silent(
                json!({ "book": book.title, "id": book.id }),
                format!("在下载《{}》。下完了没网也能读。", book.title),
                Effect::None,
            ))
        })
    }
}

struct UndownloadCap;
impl Capability for UndownloadCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.undownload",
            "删除一本书在这台设备上的下载，腾出地方。书还在书架上，联网还能读",
            json!({ "type": "object", "required": ["book"], "properties": {
                "book": { "type": "string", "description": "书的编号，或书架上完整的书名" }
            } }),
        )
        .risk(Risk::Local)
        .preview("删除《{book}》的下载")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        with(|st| {
            let book = book_arg(st, &args)?;
            if st.saved.kept.remove(&book.id).is_none() {
                bail!("《{}》没有下载。", book.title);
            }
            // 正在下它：停下。
            if st.job.as_ref().is_some_and(|j| j.keep && j.book.id == book.id) {
                st.job = None;
                st.pending.retain(|k, _| !k.starts_with("job:"));
                keep_later(st, KEEP_GAP);
            }
            evict(st);
            save(st);
            qapp::changed(&reader_addr(&book.id));
            qapp::changed("shelf");
            Ok(Outcome::silent(
                json!({ "book": book.title, "id": book.id }),
                format!("删除了《{}》的下载。", book.title),
                Effect::None,
            ))
        })
    }
}

struct LoginCap;
impl Capability for LoginCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.login",
            "在登录页上取一个新的微信读书登录二维码",
            json!({ "type": "object", "properties": {} }),
        )
        .risk(Risk::Local)
        .preview("换一个新的登录二维码")
        .on_page("login")
    }
    fn call(&self, _args: Value) -> Result<Outcome> {
        with(|st| {
            if logged_in(st) {
                bail!("已经登录了。要换账号，先退出登录。");
            }
            login_begin(st);
            Ok(Outcome::silent(json!({}), "在取新的登录二维码", Effect::None))
        })
    }
}

struct Logout;
impl Capability for Logout {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "weread.logout",
            "退出微信读书的登录，删掉这台设备上存的书架、读到哪和正文",
            json!({ "type": "object", "properties": {} }),
        )
        .risk(Risk::Local)
        .preview("退出微信读书的登录")
        .intent("退出 微信读书")
    }
    fn call(&self, _args: Value) -> Result<Outcome> {
        with(|st| {
            logout(st);
            push_cards(st);
            qapp::changed("shelf");
            qapp::changed("login");
            Ok(Outcome::silent(json!({}), "退出了微信读书的登录", Effect::None))
        })
    }
}

qapp::main!(|app| {
    app.add(ShelfCap);
    app.add(Open);
    app.add(SearchCap);
    app.add(ChapterCap);
    app.add(DownloadCap);
    app.add(UndownloadCap);
    app.add(LoginCap);
    app.add(Logout);
    app.page("login", |_| with(login_page));
    app.page("shelf", |_| with(shelf_page));
    app.page("reader", |a| with(|st| reader_page(st, a)));
    app.page("toc", |a| with(|st| toc_page(st, a)));
    app.page("search", |_| search_page());
    app.page("found", |a| with(|st| found_page(st, a)));
    app.page("book", |a| with(|st| book_page(st, a)));
    // 入口：没登录去登录，登录了去书架。家上「接着读」写完整的地址，不走这里。
    app.entry(|| with(|st| if logged_in(st) { "shelf" } else { "login" }.to_string()));
    app.on_event(on_event);
    // 开机：先按存着的数据推一次家上的两张卡。
    with(push_cards);
});

#[cfg(test)]
mod tests;
