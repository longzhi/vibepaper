//! 整条路的测试：假的服务端照微信读书网页版的样子回。
//! 测试像系统那样做事：要一页（`page_at`）、调能力（`call`）、送事件（`event`、`pump`）。

use super::*;
use host::test::{call as call_cap, event, page_at, pages, went};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};

static SERIAL: StdMutex<()> = StdMutex::new(());

/// 测试共用一份全局状态，所以一个一个跑，每个从干净的开始。
fn fresh() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    host::test::reset();
    restart();
    g
}

/// 像设备重启：内存里的状态没了，存着的数据还在。
fn restart() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    qinit();
}

fn url_of(req: &Value) -> String {
    req["url"].as_str().unwrap_or("").to_string()
}

fn header(req: &Value, name: &str) -> String {
    req["headers"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|h| h[0].as_str().is_some_and(|k| k.eq_ignore_ascii_case(name)))
        })
        .and_then(|h| h[1].as_str())
        .unwrap_or("")
        .to_string()
}

fn body_of(req: &Value) -> Value {
    req["body_b64"]
        .as_str()
        .and_then(qtypes::card::base64_decode)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

/// 把不等的请求的结果都送进 app，送到没有新的为止。
fn pump() {
    while host::test::pump() > 0 {}
}

fn timer(tag: &str) {
    event(json!({ "kind": "timer", "tag": tag }));
}

fn last_page() -> Page {
    pages().last().cloned().expect("app 没交页")
}

fn waiting(p: &Page) -> Option<&str> {
    match &p.state {
        PageState::Waiting { text } => Some(text),
        _ => None,
    }
}

fn failed(p: &Page) -> Option<&str> {
    match &p.state {
        PageState::Failed { text } => Some(text),
        _ => None,
    }
}

/// 页里的长文字：(名字, 段落, 第几段, 第几个字, 标题, 往前, 往后)。
#[allow(clippy::type_complexity)]
fn long_text(p: &Page) -> Option<(String, Vec<String>, u32, u32, Option<String>, Option<Do>, Option<Do>)> {
    let Node::Col { items, .. } = &p.tree else {
        return None;
    };
    items.iter().find_map(|n| match n {
        Node::LongText { name, paras, para, ch, title, before, after } => Some((
            name.clone(),
            paras.clone(),
            *para,
            *ch,
            title.clone(),
            before.clone(),
            after.clone(),
        )),
        _ => None,
    })
}

fn entries(p: &Page) -> Vec<Entry> {
    fn find(n: &Node) -> Option<Vec<Entry>> {
        match n {
            Node::List { items, .. } => Some(items.clone()),
            Node::Col { items, .. } | Node::Row { items, .. } => items.iter().find_map(find),
            _ => None,
        }
    }
    find(&p.tree).unwrap_or_default()
}

const BOOK: &str = "43208843";
const READER: &str = "reader?book=43208843";

/// 《朝花夕拾》的目录：章的编号和名字。
const CHAPTERS: [(i64, &str); 12] = [
    (2, "小引"),
    (119, "狗·猫·鼠"),
    (120, "阿长与《山海经》"),
    (121, "《二十四孝图》"),
    (122, "五猖会"),
    (123, "无常"),
    (124, "从百草园到三味书屋"),
    (125, "父亲的病"),
    (126, "琐记"),
    (127, "藤野先生"),
    (128, "范爱农"),
    (129, "后记"),
];

/// 《从百草园到三味书屋》开头的三段。
const GARDEN: [&str; 3] = [
    "我家的后面有一个很大的园，相传叫作百草园。现在是早已并屋子一起卖给朱文公的子孙了，连那最末次的相见也已经隔了七八年，其中似乎确凿只有一些野草；但那时却是我的乐园。",
    "不必说碧绿的菜畦，光滑的石井栏，高大的皂荚树，紫红的桑椹；也不必说鸣蝉在树叶里长吟，肥胖的黄蜂伏在菜花上，轻捷的叫天子（云雀）忽然从草间直窜向云霄里去了。单是周围的短短的泥墙根一带，就有无限趣味。油蛉在这里低唱，蟋蟀们在这里弹琴。翻开断砖来，有时会遇见蜈蚣；还有斑蝥，倘若用手指按住它的脊梁，便会拍的一声，从后窍喷出一阵烟雾。",
    "何首乌藤和木莲藤缠络着，木莲有莲房一般的果实，何首乌有臃肿的根。有人说，何首乌根是有像人形的，吃了便可以成仙，我于是常常拔它起来，牵连不断地拔起来，也曾因此弄坏了泥墙，却从来没有见过有一块根像人样。",
];

fn chapter_html(uid: i64, title: &str) -> String {
    let paras: Vec<String> = if uid == 124 {
        GARDEN.iter().map(|p| p.to_string()).collect()
    } else {
        vec![format!("这是「{title}」的第一段。"), "这是第二段。".to_string()]
    };
    let body: String = paras.iter().map(|p| format!("<p>{p}</p>")).collect();
    format!("<html><head><title>x</title></head><body><h1>{title}</h1>{body}</body></html>")
}

fn shelf_json(covers: bool) -> Value {
    let cover = |name: &str| if covers { format!("https://cdn.example/cover/{name}.jpg") } else { String::new() };
    json!({
        "books": [
            { "bookId": "100", "title": "呐喊", "author": "鲁迅", "readUpdateTime": 5, "cover": cover("100") },
            { "bookId": BOOK, "title": "朝花夕拾", "author": "鲁迅", "readUpdateTime": 9, "cover": cover("zhaohua") },
            { "bookId": "101", "title": "红楼梦", "author": "曹雪芹", "readUpdateTime": 4, "cover": cover("big") },
            { "bookId": "102", "title": "儒林外史", "author": "吴敬梓", "readUpdateTime": 0 },
            { "bookId": "103", "title": "西游记", "author": "吴承恩", "readUpdateTime": 2, "finishReading": 1 }
        ],
        "bookProgress": [
            { "bookId": BOOK, "progress": 37, "updateTime": 9 },
            { "bookId": "100", "progress": 81, "updateTime": 5 },
            { "bookId": "101", "progress": 12, "updateTime": 4 }
        ]
    })
}

/// 搜到的、不在书架上的一本书。
const FOUND: &str = "3300180150";
const FOUND_READER: &str = "reader?book=3300180150";
const FOUND_BOOK: &str = "book?id=3300180150&q=xiaowangzi";

/// 搜索「xiaowangzi」的回复，照 /web/search/global 的样子。一共 6 本：第一次给 4 本，说后面还有；第二次给 2 本。
/// 简介是这里自己写的短字，不是书的原文。
fn search_json(more: bool, covers: bool) -> Value {
    let cover = |name: &str| if covers { format!("https://cdn.example/cover/{name}.jpg") } else { String::new() };
    let book = |idx: i64, info: Value| json!({ "bookInfo": info, "searchIdx": idx, "type": 0 });
    if more {
        return json!({ "books": [
            book(5, json!({ "bookId": "3300212806", "title": "小王子（旅法译者翻译）", "author": "[法]圣埃克苏佩里", "translator": "张媛媛", "format": "epub", "newRating": 957, "newRatingCount": 310, "newRatingDetail": { "title": "神作" }, "intro": "法语直接译成中文的一个译本。" })),
            book(6, json!({ "bookId": "3300191483", "title": "The Little Prince《小王子》英文原版", "author": "Antoine de Saint-Exupéry", "format": "epub", "newRating": 810, "newRatingDetail": { "title": "" }, "intro": "英文版。" }))
        ], "parts": ["xiaowangzi"], "totalCount": 6, "hasMore": 0 });
    }
    json!({ "books": [
        book(1, json!({ "bookId": FOUND, "title": "小王子（名家名人译）", "author": "[法] 圣埃克苏佩里", "translator": "李玉民", "cover": cover("xwz"), "publisher": "团结出版社", "format": "epub", "payType": 4097, "finished": 1, "newRating": 904, "newRatingCount": 1742, "newRatingDetail": { "title": "神作" },
            "intro": "一个飞行员的飞机坏在沙漠里。他在那里遇到一个从很小的星球来的孩子。\n      孩子讲了他的星球、他的花，和他路上见过的大人。\n   这本书很短，孩子和大人都读。" })),
        book(2, json!({ "bookId": "43318721", "title": "小王子（中英文对照版）", "author": "[法]安东尼·德·圣埃克苏佩里", "translator": "丁克霞", "cover": cover("none"), "publisher": "北京时代华文书局", "format": "epub", "newRating": 905, "newRatingCount": 88, "newRatingDetail": { "title": "神作" }, "intro": "中文和英文对照着排。" })),
        book(3, json!({ "bookId": "40133525", "title": "小王子（全彩英文版）", "author": "[法]安托万·德·圣埃克苏佩里", "publisher": "江苏凤凰文艺出版社", "format": "epub", "newRating": 0, "intro": "" })),
        book(4, json!({ "bookId": BOOK, "title": "朝花夕拾", "author": "鲁迅", "format": "epub", "newRating": 921, "newRatingDetail": { "title": "" }, "intro": "鲁迅回忆小时候和年轻时候的十篇文章。" })),
        // 没有编号的不要。
        json!({ "bookInfo": { "title": "坏的一条" }, "searchIdx": 9 })
    ], "parts": ["xiaowangzi"], "totalCount": 6, "hasMore": 1 })
}

/// 一个听话的服务端：登录了的请求都给，章节正文按真的格式编。
fn server(skey: Arc<StdMutex<String>>, covers: bool) -> impl Fn(&Value) -> Result<Reply> + Send + 'static {
    move |req| {
        let url = url_of(req);
        let out = |v: Value| Ok(net::test::json_reply(v));
        if let Some(name) = url.strip_prefix("https://cdn.example/cover/") {
            assert_eq!(header(req, "Cookie"), "", "封面在别的主机上，不带 cookie");
            let body = match name {
                "zhaohua.jpg" | "xwz.jpg" => [vec![0xff, 0xd8, 0xff, 0xe0], vec![0u8; 64]].concat(),
                "big.jpg" => [vec![0xff, 0xd8], vec![0u8; COVER_MAX]].concat(),
                _ => return Ok(Reply { status: 404, headers: vec![], body: vec![] }),
            };
            return Ok(Reply { status: 200, headers: vec![], body });
        }
        let path = url.strip_prefix(BASE).unwrap_or(&url).to_string();
        let cookie = header(req, "Cookie");
        let good = format!("wr_skey={}", skey.lock().unwrap());
        let authed = cookie.contains(&good) && cookie.contains("wr_vid=7788");
        if path.starts_with("/web/login/renewal") {
            *skey.lock().unwrap() = "SKEY2".into();
            let mut r = net::test::json_reply(json!({ "succ": 1 }));
            r.headers.push((
                "set-cookie".into(),
                "wr_skey=SKEY2; Path=/; Domain=.weread.qq.com; HttpOnly".into(),
            ));
            return Ok(r);
        }
        if let Some(query) = path.strip_prefix("/web/search/global?") {
            assert_eq!(header(req, "Cookie"), "", "搜索不用登录，不带 cookie");
            assert_eq!(header(req, "Referer"), format!("{BASE}/"));
            if !query.starts_with("keyword=xiaowangzi") {
                return out(json!({ "books": [], "totalCount": 0, "hasMore": 0 }));
            }
            return match query.strip_prefix("keyword=xiaowangzi") {
                Some("") => out(search_json(false, covers)),
                Some("&maxIdx=4&count=20") => out(search_json(true, covers)),
                other => panic!("没想到的搜索 {other:?}"),
            };
        }
        if path.starts_with("/web/") && !authed {
            return out(json!({ "errCode": -2012, "errMsg": "登录超时" }));
        }
        if path.starts_with("/web/shelf/sync") {
            return out(shelf_json(covers));
        }
        if path.starts_with("/web/book/chapterInfos") {
            let id = body_of(req)["bookIds"][0].as_str().unwrap_or("").to_string();
            assert!([BOOK, FOUND].contains(&id.as_str()), "{id}");
            let list: Vec<Value> = CHAPTERS
                .iter()
                .enumerate()
                .map(|(i, (uid, title))| json!({ "chapterUid": uid, "chapterIdx": i + 1, "title": title }))
                .collect();
            return out(json!({ "data": [{ "bookId": id, "updated": list }] }));
        }
        if path.starts_with("/web/book/getProgress") {
            return out(json!({ "book": { "chapterUid": 124, "chapterIdx": 7, "chapterOffset": 0, "progress": 37 } }));
        }
        if path.starts_with("/web/reader/") {
            // 地址是散列过的编号：书 k 章。
            assert!([BOOK, FOUND].iter().any(|id| path.starts_with(&format!("/web/reader/{}k", proto::e(id)))), "{path}");
            return Ok(Reply { status: 200, headers: vec![], body: br#"<html><script>window.__INITIAL_STATE__={"reader":{"psvts":"abc123ps","pclts":"x","token":"tok9"}};(function(){})()</script></html>"#.to_vec() });
        }
        if let Some(name) = path.strip_prefix("/web/book/chapter/") {
            let b = body_of(req);
            // 签名要对：照请求体的字段重算一遍。
            let fields: Vec<(&str, String)> = ["b", "c", "r", "st", "ct", "ps", "pc", "sc", "prevChapter"]
                .iter()
                .map(|k| {
                    (
                        *k,
                        match &b[*k] {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        },
                    )
                })
                .collect();
            assert_eq!(b["s"].as_str().unwrap(), proto::sign(&proto::sorted_query(&fields)), "签名不对");
            assert_eq!(b["ps"], "abc123ps");
            assert_eq!(b["pc"].as_str().unwrap(), proto::e(&b["ct"].to_string()));
            assert!([BOOK, FOUND].iter().any(|id| b["b"].as_str() == Some(proto::e(id).as_str())));
            let (uid, title) = CHAPTERS
                .iter()
                .find(|(uid, _)| b["c"].as_str() == Some(proto::e(&uid.to_string()).as_str()))
                .expect("没有这一章");
            // 整章编好，切成三段，每段带自己的 MD5 头。
            let whole = proto::encode(&chapter_html(*uid, title));
            let enc = &whole[32..];
            let (a, rest) = enc.split_at(enc.len() / 3);
            let (m, z) = rest.split_at(rest.len() / 2);
            let part = match name {
                "e_0" => a,
                "e_1" => m,
                "e_3" => z,
                other => panic!("没想到的分片 {other}"),
            };
            let shard = format!("{}{}", format!("{:x}", md5::compute(part.as_bytes())).to_uppercase(), part);
            return Ok(Reply { status: 200, headers: vec![], body: shard.into_bytes() });
        }
        if path.starts_with("/web/book/read") {
            return out(json!({ "succ": 1 }));
        }
        out(json!({}))
    }
}

fn good_server() -> impl Fn(&Value) -> Result<Reply> + Send + 'static {
    server(Arc::new(StdMutex::new("SKEY1".to_string())), false)
}

/// 服务端加上登录：拿码，问到第三次算扫了、确认了。
fn login_server(polls: Arc<StdMutex<i32>>) -> impl Fn(&Value) -> Result<Reply> + Send + 'static {
    let inner = good_server();
    move |req| {
        let url = url_of(req);
        if url.ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(json!({ "uid": "0f8fad5b-d9cb-469f-a165-70867728950e" })));
        }
        if url.contains("/api/auth/getLoginInfo") {
            assert!(url.contains("uid=0f8fad5b"));
            let mut n = polls.lock().unwrap();
            *n += 1;
            return Ok(net::test::json_reply(if *n < 3 {
                json!({ "succeed": false, "logicCode": "WAIT" })
            } else {
                json!({ "succeed": true, "webLoginVid": 7788, "accessToken": "SKEY1", "refreshToken": "R/T=" })
            }));
        }
        inner(req)
    }
}

fn log_in_directly() {
    with(|st| {
        st.saved.cookies.insert("wr_vid".into(), "7788".into());
        st.saved.cookies.insert("wr_skey".into(), "SKEY1".into());
        st.saved.cookies.insert("wr_rt".into(), "RT".into());
        st.saved.skey_at = now();
        save(st);
    });
}

/// 登录好，书架取到，打开《朝花夕拾》取到正文。
fn open_the_book() {
    log_in_directly();
    assert!(waiting(&page_at("shelf").unwrap()).is_some());
    pump();
    assert!(waiting(&page_at(READER).unwrap()).is_some());
    pump();
}

fn position(name: &str, para: u32, ch: u32, end_para: u32, end_ch: u32) {
    event(json!({ "kind": "position", "page": READER, "name": name, "para": para, "ch": ch, "end_para": end_para, "end_ch": end_ch }));
}

#[test]
fn entry_goes_to_login_then_scan_then_shelf() {
    let _g = fresh();
    let polls = Arc::new(StdMutex::new(0));
    net::test::set(login_server(polls.clone()));
    // 没登录：入口去登录页。还没拿到码，页的状态是在等。
    let p = page_at("").unwrap();
    assert_eq!((p.ref_.as_str(), p.parent.as_deref()), ("login", None));
    assert!(waiting(&p).unwrap().contains("二维码"));
    with(|st| assert_eq!(card_now(st).fields.get("signed_out").map(String::as_str), Some("1")));
    // 码取到了：登录页上有图和「换一个新码」。
    timer("login_begin");
    let p = last_page();
    assert_eq!((p.ref_.as_str(), p.title.as_str()), ("login", "登录微信读书"));
    let text = p.lines().join("\n");
    assert!(text.contains("用手机上的微信扫这个码") && text.contains("（图：登录微信读书的二维码）"), "{text}");
    assert_eq!(p.doings(), vec![("换一个新码".to_string(), Do::call("weread.login", json!({})))]);
    assert_eq!(p.caps.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["weread.login"], "只在登录页能调");
    assert!(page_at("shelf").unwrap().lines().join("").contains("扫码登录"), "没登录的人来到书架");
    // 定时器到点一次，问一次。第三次：扫了，在手机上点了确认。没有输数字这一步。
    for _ in 0..3 {
        timer("login");
        pump();
    }
    assert_eq!(*polls.lock().unwrap(), 3);
    assert!(went().contains(&"shelf".to_string()), "登录好了去书架");
    // 书架：最近读的在前，一本一条，点了去阅读页。
    let p = page_at("shelf").unwrap();
    assert_eq!((p.title.as_str(), p.parent.as_deref(), p.bare), ("书架", None, false));
    let es = entries(&p);
    assert_eq!(es.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["朝花夕拾", "呐喊", "红楼梦", "西游记", "儒林外史"]);
    assert_eq!(es.iter().map(|e| e.note.as_deref().unwrap()).collect::<Vec<_>>(), ["37%", "81%", "12%", "读完了", "还没读"]);
    assert_eq!(es[0].then, Some(Do::go(READER)));
    assert!(es.iter().all(|e| !e.mark && e.image.is_none()));
    with(|st| {
        assert_eq!(st.saved.cookies["wr_vid"], "7788");
        assert_eq!(st.saved.cookies["wr_rt"], "R%2FT%3D");
        assert!(st.saved.cookies.contains_key("wr_fp"));
        assert!(matches!(st.login, LoginState::Idle));
        let f = card_now(st).fields;
        assert_eq!((f["signed_in"].as_str(), f["count"].as_str(), f["shelf"].as_str()), ("1", "5", "书架 · 5 本"));
        assert!(!f.contains_key("signed_out"));
    });
    // 已经登录的人来到登录页。
    let p = page_at("login").unwrap();
    assert_eq!(p.doings(), vec![("去书架".to_string(), Do::go("shelf"))]);
    // 存下来了：重新起来还是登录着的，入口去书架。
    restart();
    assert_eq!(page_at("").unwrap().ref_, "shelf");
}

#[test]
fn login_turns_the_tokens_into_web_cookies_and_keeps_what_the_server_set() {
    let _g = fresh();
    let inner = login_server(Arc::new(StdMutex::new(2)));
    let inits = Arc::new(StdMutex::new(Vec::<Value>::new()));
    let i2 = inits.clone();
    net::test::set(move |req: &Value| {
        if url_of(req).ends_with("/web/login/session/init") {
            i2.lock().unwrap().push(body_of(req));
            let mut r = net::test::json_reply(json!({ "success": 1 }));
            r.headers.push(("set-cookie".into(), "wr_skey=SKEY1; Path=/; Domain=.weread.qq.com; HttpOnly".into()));
            r.headers.push(("set-cookie".into(), "wr_rt=WEB_RT; Path=/; Domain=.weread.qq.com; HttpOnly".into()));
            return Ok(r);
        }
        inner(req)
    });
    page_at("");
    timer("login_begin");
    timer("login");
    pump();
    // 扫码登录拿到的 token 换了一次网页的 cookie，带着 vid、skey、rt。
    let sent = inits.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0]["vid"].clone(), sent[0]["skey"].clone(), sent[0]["rt"].clone()), (json!(7788), json!("SKEY1"), json!("R/T=")));
    // 服务端设的 wr_rt 留着，不拿自己拼的盖掉。
    with(|st| {
        assert_eq!(st.saved.cookies["wr_rt"], "WEB_RT");
        assert_eq!(st.saved.cookies["wr_vid"], "7788");
    });
}

#[test]
fn expired_qr_tells_the_person_and_offers_a_new_one() {
    let _g = fresh();
    net::test::set(move |req| {
        if url_of(req).ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(json!({ "uid": "uid-1234" })));
        }
        Ok(net::test::json_reply(json!({ "succeed": false, "logicCode": "WAIT" })))
    });
    page_at("login");
    timer("login_begin");
    assert!(matches!(with(|st| st.login.clone()), LoginState::Shown(_)));
    // 问服务端的那条线没有回音时，过期的定时器自己到点。
    timer("login_deadline");
    let p = last_page();
    let text = p.lines().join("\n");
    assert!(text.contains("这个码过期了") && !text.contains("（图"), "{text}");
    assert!(p.state.is_normal());
    // 点「换一个新码」：先在等，再出新码。
    let (label, then) = p.doings()[0].clone();
    assert_eq!((label.as_str(), then), ("换一个新码", Do::call("weread.login", json!({}))));
    assert_eq!(call_cap("weread.login", json!({}))["isError"], false);
    assert!(waiting(&last_page()).is_some());
    timer("login_begin");
    assert!(last_page().lines().join("").contains("（图"));
    // 过期以后晚到的定时器不弄坏别的。
    with(|st| st.login = LoginState::Idle);
    timer("login_deadline");
    assert!(matches!(with(|st| st.login.clone()), LoginState::Idle));
}

#[test]
fn no_network_at_login_is_a_failed_page_and_asking_again_retries() {
    let _g = fresh();
    net::test::set(|_| bail!("断网了"));
    assert!(waiting(&page_at("login").unwrap()).is_some());
    timer("login_begin");
    let text = failed(&last_page()).unwrap().to_string();
    assert!(text.starts_with("没登录成\n") && text.contains("没有连上网"), "{text}");
    // 系统的「再试」是再要一次这一页：app 再去取码。
    assert!(waiting(&page_at("login").unwrap()).is_some());
    assert!(matches!(with(|st| st.login.clone()), LoginState::Getting));
}

#[test]
fn read_a_book_by_address() {
    let _g = fresh();
    net::test::set(good_server());
    log_in_directly();
    // 书架还没取到：在等。取到了：正常。
    assert!(waiting(&page_at("shelf").unwrap()).unwrap().contains("书架"));
    pump();
    assert_eq!(entries(&last_page()).len(), 5);
    // 阅读页：先是在等，带一句完整的话。等的时候有系统栏，有上一层。
    let p = page_at(READER).unwrap();
    assert_eq!(waiting(&p), Some("在取《朝花夕拾》。第一次打开要联网，几秒钟。"));
    assert_eq!((p.title.as_str(), p.parent.as_deref(), p.bare), ("朝花夕拾", Some("shelf"), false));
    assert!(with(|st| st.saved.last.is_none()), "去某一页不改变「最近读的是哪本」");
    pump();
    // 取到了：长文字。别的设备读到第 7 篇，跟过去。
    let p = last_page();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), (READER, "朝花夕拾", Some("shelf"), true));
    assert!(p.state.is_normal());
    let (name, paras, para, ch, title, before, after) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), para, ch, title.as_deref()), ("124", 0, 0, Some("从百草园到三味书屋")));
    assert_eq!(paras, GARDEN, "章名不在段落里，段落开头不加空格");
    assert_eq!(before, Some(Do::call("weread.chapter", json!({ "book": BOOK, "to": "prev" }))));
    assert_eq!(after, Some(Do::call("weread.chapter", json!({ "book": BOOK, "to": "next" }))));
    assert_eq!(p.spoken, "《朝花夕拾》，从百草园到三味书屋，读了 37%。");
    assert_eq!(p.handed[0], Node::link("目录", "toc?book=43208843"));
    assert_eq!(p.handed[1], Node::progress(0.37).label("第 7 篇，共 12 篇"));
    assert!(p.lines().contains(&"37%".to_string()));
    assert!(p.buttons().is_empty() && !p.lines().join("").contains("稍等"));
    // 正文存下了，进度报过一次。
    assert!(host::data_read(&chapter_key(BOOK, 124)).is_some());
    let reads = || -> Vec<Value> { net::test::log().into_iter().filter(|r| url_of(r).ends_with("/web/book/read")).collect() };
    assert_eq!(reads().len(), 1);
    let b = body_of(&reads()[0]);
    assert_eq!(b["b"].as_str().unwrap(), proto::e(BOOK));
    assert_eq!(b["appId"].as_str().unwrap(), proto::app_id(proto::UA));
    assert!(b["s"].is_string() && b.get("rt").is_none());

    // 人翻了一屏：控件报位置。位置原样存下，这本书成了最近读的，家上的卡跟着变。
    let before_pages = pages().len();
    let end = GARDEN[1].chars().count() as u32;
    position("124", 1, 40, 1, end);
    with(|st| {
        let rd = &st.saved.books[BOOK];
        assert_eq!((rd.para, rd.ch, rd.at), (1, 40, 6));
        assert_eq!(st.saved.last.as_deref(), Some(BOOK));
        let f = card_now(st).fields;
        assert_eq!(f["has_book"], "1");
        assert_eq!((f["title"].as_str(), f["author"].as_str()), ("朝花夕拾", "鲁迅"));
        assert_eq!(f["chapter"], "第 7 篇 · 从百草园到三味书屋");
        assert_eq!(f["pct"], rd.pct.to_string());
        assert_eq!(f["pct_text"], format!("读了 {}%", rd.pct));
        assert!(f["when"].starts_with("今天 "), "{}", f["when"]);
        assert_eq!(f["go"], "weread/reader?book=43208843");
        assert!((50..58).contains(&rd.pct), "第 7 篇读了一半多：{}", rd.pct);
        let r = card_recent(st);
        assert_eq!(r.fields["n"], "4");
        assert_eq!((r.fields["r1_title"].as_str(), r.fields["r1_author"].as_str(), r.fields["r1_note"].as_str()), ("呐喊", "鲁迅", "读了 81%"));
        assert_eq!(r.fields["r1_go"], "weread/reader?book=100");
        assert_eq!((r.fields["r3_title"].as_str(), r.fields["r3_note"].as_str()), ("西游记", "读完了"));
        assert_eq!((r.fields["r4_title"].as_str(), r.fields["r4_note"].as_str()), ("儒林外史", "还没读"));
        assert!(!r.fields.values().any(|v| v == "朝花夕拾"), "不含接着读的那一本");
        assert!(!r.spoken.is_empty() && !card_now(st).spoken.is_empty());
    });
    // 百分比变了，阅读页说一次变了。交出来的位置和控件报的一样。
    assert_eq!(pages().len(), before_pages + 1);
    let (_, _, para, ch, ..) = long_text(&last_page()).unwrap();
    assert_eq!((para, ch), (1, 40));
    // 同一屏再报一次：百分比没变，不说。进度报得不勤：三十秒里只报一次。
    position("124", 1, 40, 1, end);
    assert_eq!(pages().len(), before_pages + 1);
    assert_eq!(reads().len(), 1);
    // 别的章晚到的位置不要。
    position("2", 0, 5, 1, 0);
    assert_eq!(with(|st| st.saved.books[BOOK].para), 1);
    // 书架上这一本标成在读。
    let es = entries(&page_at("shelf").unwrap());
    assert!(es[0].mark && es[0].note.as_deref().unwrap().starts_with("在读 · "), "{:?}", es[0]);

    // 重启：同一个地址交出同一个位置。断了网也行，这一章存着。
    net::test::set(|_| bail!("断网了"));
    restart();
    let p = page_at(READER).unwrap();
    let (name, _, para, ch, ..) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), para, ch), ("124", 1, 40));
    assert!(p.state.is_normal());
    with(|st| assert_eq!(card_now(st).fields["chapter"], "第 7 篇 · 从百草园到三味书屋"));
}

#[test]
fn chapter_capability_moves_next_prev_and_by_id() {
    let _g = fresh();
    net::test::set(good_server());
    open_the_book();
    went();
    let turn = |to: &str| call_cap("weread.chapter", json!({ "book": BOOK, "to": to }));
    // 下一章：位置回到开头。这一章还没取，先在等。
    assert_eq!(turn("next")["isError"], false);
    assert_eq!(went(), vec![READER.to_string()]);
    assert!(waiting(&last_page()).is_some());
    pump();
    let (name, paras, para, ch, title, ..) = long_text(&last_page()).unwrap();
    assert_eq!((name.as_str(), para, ch, title.as_deref()), ("125", 0, 0, Some("父亲的病")));
    assert_eq!(paras, ["这是「父亲的病」的第一段。", "这是第二段。"]);
    // 上一章：位置写成比最后一段大一，控件显示最后一屏。这一章存着，不用等。
    assert_eq!(turn("prev")["isError"], false);
    let (name, paras, para, ch, ..) = long_text(&last_page()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("124", paras.len() as u32, 0));
    // 控件把真的位置报回来，app 照常存。
    position("124", 2, 30, 2, 60);
    let (_, _, para, ch, ..) = long_text(&page_at(READER).unwrap()).unwrap();
    assert_eq!((para, ch), (2, 30));
    // 按编号去最后一章：没有往后。再往后是错。
    assert_eq!(turn("129")["isError"], false);
    pump();
    let (name, _, para, _, title, before, after) = long_text(&last_page()).unwrap();
    assert_eq!((name.as_str(), para, title.as_deref()), ("129", 0, Some("后记")));
    assert!(before.is_some() && after.is_none());
    assert_eq!(turn("next")["isError"], true);
    // 第一章没有往前。
    assert_eq!(turn("2")["isError"], false);
    pump();
    let (name, .., before, after) = long_text(&last_page()).unwrap();
    assert_eq!(name, "2");
    assert!(before.is_none() && after.is_some());
    assert_eq!(turn("prev")["isError"], true);
    assert_eq!(turn("9999")["isError"], true);
    // 目录：每章一条，现在这一章标着，点了调同一个能力。
    let p = page_at("toc?book=43208843").unwrap();
    assert_eq!((p.title.as_str(), p.parent.as_deref(), p.bare), ("目录", Some(READER), false));
    assert!(p.lines().contains(&"鲁迅 · 12 篇".to_string()), "{:?}", p.lines());
    let es = entries(&p);
    assert_eq!(es.len(), 12);
    assert!(es[0].mark && es[0].note.as_deref() == Some("在读"));
    assert!(!es[6].mark && es[6].note.is_none());
    assert_eq!(es[6].then, Some(Do::call("weread.chapter", json!({ "book": BOOK, "to": "124" }))));
}

#[test]
fn open_capability_finds_a_book_by_part_of_its_title() {
    let _g = fresh();
    net::test::set(good_server());
    log_in_directly();
    // 书架还没取：能力自己去取。
    let r = call_cap("weread.open", json!({ "book": "《朝花》", "chapter": "藤野" }));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(went(), vec![READER.to_string()]);
    pump();
    let (name, _, _, _, title, ..) = long_text(&last_page()).unwrap();
    assert_eq!((name.as_str(), title.as_deref()), ("127", Some("藤野先生")), "目录取到以后去人要的那一章");
    assert_eq!(call_cap("weread.open", json!({ "book": "没有的书" }))["isError"], true);
    // 不写书名：上次读的那本。
    position("127", 0, 0, 1, 0);
    assert_eq!(call_cap("weread.open", json!({}))["isError"], false);
    assert_eq!(went(), vec![READER.to_string()]);
}

#[test]
fn no_network_makes_the_page_failed_and_asking_again_retries() {
    let _g = fresh();
    net::test::set(good_server());
    log_in_directly();
    page_at("shelf");
    pump();
    net::test::set(|_| bail!("断网了"));
    assert!(waiting(&page_at(READER).unwrap()).is_some());
    pump();
    let p = last_page();
    assert_eq!(p.ref_, READER);
    assert_eq!(failed(&p), Some("没取到这本书\n设备没有连上网。连上 Wi‑Fi 以后再试。"));
    assert_eq!((p.parent.as_deref(), p.bare), (Some("shelf"), false));
    // 系统的「再试」是再要一次这一页：app 再去取。网好了就取到。
    net::test::set(good_server());
    assert!(waiting(&page_at(READER).unwrap()).is_some());
    pump();
    assert!(long_text(&last_page()).is_some());
    // 书架上没有的书。
    assert!(failed(&page_at("reader?book=nope").unwrap()).is_some());
}

#[test]
fn expired_session_renews_once_and_goes_on() {
    let _g = fresh();
    // 服务端只认 SKEY0，手里的是过期的 SKEY1：第一次被拒，续期拿到 SKEY2，再来一次。
    let paths = || -> Vec<String> { net::test::log().iter().map(|r| url_of(r).replace(BASE, "")).collect() };
    let want = ["/web/shelf/sync", "/web/login/renewal", "/web/shelf/sync"];
    // 页走的不等的路。
    net::test::set(server(Arc::new(StdMutex::new("SKEY0".to_string())), false));
    log_in_directly();
    page_at("shelf");
    pump();
    assert_eq!(entries(&last_page()).len(), 5);
    with(|st| assert_eq!(st.saved.cookies["wr_skey"], "SKEY2"));
    assert_eq!(paths(), want);
    // 能力走的等的路。
    net::test::set(server(Arc::new(StdMutex::new("SKEY0".to_string())), false));
    let r = call_cap("weread.shelf", json!({}));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(paths(), want);
}

#[test]
fn rate_limit_stops_and_tells_the_person() {
    let _g = fresh();
    net::test::set(|_| {
        Ok(Reply {
            status: 499,
            headers: vec![],
            body: r#"{"errCode":-2014,"errMsg":"请求频率超限"}"#.as_bytes().to_vec(),
        })
    });
    log_in_directly();
    page_at("shelf");
    pump();
    assert!(failed(&last_page()).unwrap().contains("太勤了"));
    assert_eq!(net::test::log().len(), 1);
    // 五分钟里再要这一页：不再问服务端。
    assert!(failed(&page_at("shelf").unwrap()).unwrap().contains("太勤了"));
    assert!(call_cap("weread.shelf", json!({}))["isError"] == true);
    assert_eq!(net::test::log().len(), 1);
}

#[test]
fn capabilities_are_declared_under_the_app_name() {
    let _g = fresh();
    let specs = [ShelfCap.spec(), Open.spec(), ChapterCap.spec(), LoginCap.spec(), Logout.spec(), SearchCap.spec(), DownloadCap.spec(), UndownloadCap.spec()];
    assert_eq!(
        specs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["weread.shelf", "weread.open", "weread.chapter", "weread.login", "weread.logout", "weread.search", "weread.download", "weread.undownload"]
    );
    assert!(specs.iter().all(|s| !s.description.is_empty()));
    assert_eq!(specs.iter().map(|s| s.page.as_deref()).collect::<Vec<_>>(), [None, None, None, Some("login"), None, None, None, None]);
    assert_eq!((specs[2].risk, specs[3].risk, specs[5].risk), (Risk::Local, Risk::Local, Risk::Remote));
    assert_eq!((specs[6].risk, specs[7].risk), (Risk::Remote, Risk::Local));
    // 没登录时说清楚要做什么。
    net::test::set(|_| bail!("不该联网"));
    let e = ShelfCap.call(json!({})).unwrap_err().to_string();
    assert!(e.contains("还没登录"));
}

#[test]
fn logout_forgets_everything() {
    let _g = fresh();
    net::test::set(good_server());
    open_the_book();
    position("124", 1, 0, 2, 0);
    assert_eq!(call_cap("weread.logout", json!({}))["isError"], false);
    assert!(host::data_read(&chapter_key(BOOK, 124)).is_none());
    with(|st| {
        assert!(!logged_in(st) && st.saved.shelf.is_empty() && st.saved.books.is_empty());
        let f = card_now(st).fields;
        assert_eq!(f.keys().collect::<Vec<_>>(), ["signed_out"]);
        assert_eq!(card_recent(st).fields["n"], "0");
    });
    assert_eq!(page_at("").unwrap().ref_, "login");
    assert!(page_at(READER).unwrap().lines().join("").contains("扫码登录"));
}

#[test]
fn covers_are_fetched_one_at_a_time_and_only_small_jpegs_are_kept() {
    let _g = fresh();
    net::test::set(server(Arc::new(StdMutex::new("SKEY1".to_string())), true));
    log_in_directly();
    page_at("shelf");
    pump();
    let es = entries(&page_at("shelf").unwrap());
    assert_eq!(es[0].image.as_deref(), Some("cover-43208843.jpg"));
    assert!(es[1..].iter().all(|e| e.image.is_none()), "取不到的、太大的不存");
    assert!(host::data_read("cover-43208843.jpg").is_some() && host::data_read("cover-101.jpg").is_none());
    let covers = || net::test::log().iter().filter(|r| url_of(r).contains("/cover/")).count();
    assert_eq!(covers(), 3);
    // 有的不再取。取不到的这次开机不再取。
    page_at("shelf");
    pump();
    assert_eq!(covers(), 3);
    // 接着读的那一本有封面：家上的卡是图卡。
    with(|st| assert!(matches!(card_now(st).body, CardBody::Image { .. })));
}

fn searches() -> Vec<String> {
    net::test::log().iter().map(url_of).filter(|u| u.contains("/web/search/")).map(|u| u.replace(BASE, "")).collect()
}

#[test]
fn search_page_has_one_input_and_the_button_calls_the_capability() {
    let _g = fresh();
    net::test::set(|_| bail!("不该联网"));
    let p = page_at("search").unwrap();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), ("search", "搜索书", Some("shelf"), false));
    assert!(p.state.is_normal() && !p.spoken.is_empty());
    let Node::Col { items, .. } = &p.tree else { panic!("不是一列") };
    let inputs: Vec<&Node> = items.iter().filter(|n| matches!(n, Node::Input { .. })).collect();
    assert_eq!(inputs, [&Node::input("q").label("书名或作者").hint("拼音或英文，例如 xiaowangzi")]);
    assert!(p.lines().join("").contains("不能打中文"), "{:?}", p.lines());
    // 按钮不带参数：系统把输入框的值当参数 q 带过去。
    assert_eq!(p.doings(), vec![("搜索".to_string(), Do::call("weread.search", json!({})))]);
    // 没写字：用人话说。不联网，哪也不去。
    for args in [json!({}), json!({ "q": "   " })] {
        assert_eq!(call_cap("weread.search", args.clone())["isError"], true);
        assert_eq!(SearchCap.call(args).unwrap_err().to_string(), "还没有写要搜的字。写上书名或作者再搜。");
    }
    assert!(went().is_empty() && net::test::log().is_empty());
    // 写了字：去掉两头的空格，去「搜到的书」那一页。那一页先在等，联网是它发的。
    net::test::set(good_server());
    let r = call_cap("weread.search", json!({ "q": "  xiaowangzi " }));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(went(), vec!["found?q=xiaowangzi".to_string()]);
    assert_eq!((last_page().ref_.as_str(), waiting(&last_page())), ("found?q=xiaowangzi", Some("在搜「xiaowangzi」。几秒钟。")));
    assert_eq!(searches().len(), 1);
    pump();
    assert_eq!(entries(&last_page()).len(), 4);
    // 书架上有去搜索的按钮。
    log_in_directly();
    page_at("shelf");
    pump();
    let p = page_at("shelf").unwrap();
    assert!(p.doings().contains(&("搜索书".to_string(), Do::go("search"))), "{:?}", p.doings());
    assert_eq!(entries(&p).len(), 5);
}

#[test]
fn found_page_waits_then_lists_then_gets_more() {
    let _g = fresh();
    net::test::set(good_server());
    // 没登录也能搜：这个接口不用登录。
    let p = page_at("found?q=xiaowangzi").unwrap();
    assert_eq!(waiting(&p), Some("在搜「xiaowangzi」。几秒钟。"));
    assert_eq!((p.title.as_str(), p.parent.as_deref()), ("搜到的书", Some("search")));
    // 还在等时再要一次这一页：不再发一次。
    assert!(waiting(&page_at("found?q=xiaowangzi").unwrap()).is_some());
    pump();
    assert_eq!(searches(), ["/web/search/global?keyword=xiaowangzi"]);
    let p = last_page();
    assert_eq!((p.ref_.as_str(), p.parent.as_deref()), ("found?q=xiaowangzi", Some("search")));
    assert!(p.state.is_normal());
    let es = entries(&p);
    assert_eq!(es.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["小王子（名家名人译）", "小王子（中英文对照版）", "小王子（全彩英文版）", "朝花夕拾"]);
    assert_eq!(es[0].sub.as_deref(), Some("[法] 圣埃克苏佩里"));
    assert_eq!(es.iter().map(|e| e.note.as_deref()).collect::<Vec<_>>(), [Some("90.4% · 神作"), Some("90.5% · 神作"), None, Some("92.1%")]);
    assert_eq!(es[0].then, Some(Do::go(FOUND_BOOK)));
    assert!(p.lines().contains(&"一共 6 本".to_string()), "{:?}", p.lines());
    assert_eq!(p.spoken, "搜「xiaowangzi」，一共 6 本，这里有 4 本。第一本是《小王子（名家名人译）》。");
    // 后面还有：一个按钮，去同一页，地址里写着已经看到了 4 本。
    let more = "found?q=xiaowangzi&from=4";
    assert_eq!(p.doings().last(), Some(&("再取 20 本".to_string(), Do::go(more))));
    // 结果在手里：再要这一页不联网。
    assert!(page_at("found?q=xiaowangzi").unwrap().state.is_normal());
    assert_eq!(searches().len(), 1);
    // 多要的那一页：先在等，取到了接在后面。
    assert!(waiting(&page_at(more).unwrap()).is_some());
    pump();
    assert_eq!(searches()[1], "/web/search/global?keyword=xiaowangzi&maxIdx=4&count=20");
    let p = last_page();
    assert_eq!((p.ref_.as_str(), entries(&p).len()), (more, 6));
    assert_eq!(entries(&p)[5].note.as_deref(), Some("81.0%"));
    assert!(!p.doings().iter().any(|(label, _)| label.starts_with("再取")), "没有更多了");
    assert_eq!(entries(&page_at("found?q=xiaowangzi").unwrap()).len(), 6);
    assert_eq!(searches().len(), 2);
}

#[test]
fn found_page_says_failed_and_empty_in_plain_words() {
    let _g = fresh();
    // 断网：出错，第一行是短的一句。
    net::test::set(|_| bail!("断网了"));
    assert!(waiting(&page_at("found?q=xiaowangzi").unwrap()).is_some());
    pump();
    let p = last_page();
    assert_eq!(failed(&p), Some("没搜成\n设备没有连上网。连上 Wi‑Fi 以后再试。"));
    assert_eq!((p.ref_.as_str(), p.parent.as_deref()), ("found?q=xiaowangzi", Some("search")));
    // 系统的「再试」是再要一次这一页：app 再去搜。
    net::test::set(good_server());
    assert!(waiting(&page_at("found?q=xiaowangzi").unwrap()).is_some());
    pump();
    assert_eq!(entries(&last_page()).len(), 4);
    // 服务端回了错。
    net::test::set(|_| Ok(net::test::json_reply(json!({ "errCode": -2041, "errMsg": "参数不对" }))));
    page_at("found?q=abc");
    pump();
    assert_eq!(failed(&last_page()), Some("没搜成\n微信读书没有给结果：参数不对（-2041）。"));
    // 太勤了：停五分钟，这五分钟里不再问。
    net::test::set(|_| Ok(Reply { status: 499, headers: vec![], body: br#"{"errCode":-2014}"#.to_vec() }));
    page_at("found?q=abc");
    pump();
    assert!(failed(&last_page()).unwrap().contains("太勤了"));
    assert!(failed(&page_at("found?q=abc").unwrap()).unwrap().contains("太勤了"));
    assert_eq!(net::test::log().len(), 1);
    with(|st| st.cool_until = 0);
    // 一本都没搜到。中文的字在地址里编过码。
    net::test::set(good_server());
    let addr = found_addr("小王子");
    assert!(waiting(&page_at(&addr).unwrap()).is_some());
    pump();
    assert_eq!(searches(), ["/web/search/global?keyword=%E5%B0%8F%E7%8E%8B%E5%AD%90"]);
    let p = last_page();
    assert!(p.state.is_normal() && entries(&p).is_empty());
    assert!(p.lines().contains(&"没有搜到书。换几个字再搜。".to_string()), "{:?}", p.lines());
    assert_eq!(p.spoken, "没有搜到「小王子」。");
    assert_eq!(p.doings(), vec![]);
    // 地址里没有要搜的字。
    assert!(failed(&page_at("found").unwrap()).unwrap().starts_with("没有要搜的字\n"));
}

#[test]
fn book_page_shows_what_the_search_gave() {
    let _g = fresh();
    net::test::set(server(Arc::new(StdMutex::new("SKEY1".to_string())), true));
    log_in_directly();
    page_at("shelf");
    pump();
    page_at("found?q=xiaowangzi");
    pump();
    // 介绍页：上一层是那一次搜索。封面还没有，这时去取。
    let p = page_at(FOUND_BOOK).unwrap();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), (FOUND_BOOK, "书的介绍", Some("found?q=xiaowangzi"), false));
    let lines = p.lines();
    for want in ["小王子（名家名人译）", "[法] 圣埃克苏佩里", "李玉民 译", "推荐值 90.4% · 神作", "团结出版社", "一个飞行员的飞机坏在沙漠里。他在那里遇到一个从很小的星球来的孩子。"] {
        assert!(lines.contains(&want.to_string()), "少了「{want}」：{lines:?}");
    }
    assert!(!lines.join("").contains("（图"));
    assert_eq!(p.doings(), vec![("开始读".to_string(), Do::call("weread.open", json!({ "book": FOUND })))]);
    assert_eq!(p.spoken, "《小王子（名家名人译）》，作者[法] 圣埃克苏佩里，推荐值 90.4% · 神作。");
    // 简介是长文字：三段，段落开头不带空格。
    let (name, paras, para, ch, ..) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), paras.len(), para, ch), ("intro-3300180150", 3, 0, 0));
    assert_eq!(paras[1], "孩子讲了他的星球、他的花，和他路上见过的大人。");
    // 封面取到了：这一页变了，带着图。只是看介绍的书，封面不存成文件。
    pump();
    let p = last_page();
    assert_eq!(p.ref_, FOUND_BOOK);
    assert!(p.lines().contains(&"（图：《小王子（名家名人译）》的封面）".to_string()), "{:?}", p.lines());
    assert!(host::data_read(&cover_key(FOUND)).is_none());
    // 取不到封面的书：没有图，不再取。
    let other = "book?id=43318721&q=xiaowangzi";
    page_at(other);
    pump();
    let covers = || net::test::log().iter().filter(|r| url_of(r).contains("/cover/")).count();
    let n = covers();
    assert!(!page_at(other).unwrap().lines().join("").contains("（图"));
    pump();
    assert_eq!(covers(), n);
    // 没有推荐值、没有简介的书。
    let p = page_at("book?id=40133525&q=xiaowangzi").unwrap();
    assert!(long_text(&p).is_none() && !p.lines().join("").contains("推荐值"));
    // 看介绍不改存着的数据。
    with(|st| assert!(st.saved.others.is_empty() && st.saved.books.is_empty()));
    // 没有这本书的介绍。地址里没有搜索的字时，上一层是书架。
    let p = page_at("book?id=nope").unwrap();
    assert!(failed(&p).unwrap().starts_with("没有这本书的介绍\n"));
    assert_eq!(p.parent.as_deref(), Some("shelf"));
    // 书架上的书也有介绍页。没登录时不给「开始读」，给「扫码登录」。
    let p = page_at("book?id=100").unwrap();
    assert!(p.lines().contains(&"呐喊".to_string()) && p.lines().contains(&"鲁迅".to_string()), "{:?}", p.lines());
    with(|st| st.saved.cookies.clear());
    assert_eq!(page_at(FOUND_BOOK).unwrap().doings(), vec![("扫码登录".to_string(), Do::go("login"))]);
}

#[test]
fn a_found_book_that_is_not_on_the_shelf_opens_in_the_reader() {
    let _g = fresh();
    net::test::set(server(Arc::new(StdMutex::new("SKEY1".to_string())), true));
    log_in_directly();
    page_at("shelf");
    pump();
    // 还没搜到的书，阅读页不认。
    assert!(failed(&page_at(FOUND_READER).unwrap()).is_some());
    page_at("found?q=xiaowangzi");
    pump();
    page_at(FOUND_BOOK);
    pump();
    went();
    // 点「开始读」：调 weread.open，带书的编号。
    let r = call_cap("weread.open", json!({ "book": FOUND }));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(went(), vec![FOUND_READER.to_string()]);
    // 书名、作者、封面记在这台设备上。书架没有变。
    with(|st| {
        assert_eq!(st.saved.others.iter().map(|b| (b.id.as_str(), b.title.as_str(), b.author.as_str())).collect::<Vec<_>>(), [(FOUND, "小王子（名家名人译）", "[法] 圣埃克苏佩里")]);
        assert_eq!(st.saved.shelf.len(), 5);
    });
    assert!(host::data_read(&cover_key(FOUND)).is_some(), "介绍页上取到的封面存成了文件");
    // 阅读页：先在等，再是长文字。
    let p = page_at(FOUND_READER).unwrap();
    assert_eq!(waiting(&p), Some("在取《小王子（名家名人译）》。第一次打开要联网，几秒钟。"));
    pump();
    let p = last_page();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), (FOUND_READER, "小王子（名家名人译）", Some("shelf"), true));
    let (name, paras, ..) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), paras), ("124", GARDEN.map(String::from).to_vec()));
    // 目录。
    let p = page_at("toc?book=3300180150").unwrap();
    assert_eq!((entries(&p).len(), p.parent.as_deref()), (12, Some(FOUND_READER)));
    assert!(p.lines().contains(&"[法] 圣埃克苏佩里 · 12 篇".to_string()), "{:?}", p.lines());
    // 读了一屏：家上「接着读」是这本书。书架的清单里没有它。
    event(json!({ "kind": "position", "page": FOUND_READER, "name": "124", "para": 1, "ch": 0, "end_para": 2, "end_ch": 0 }));
    with(|st| {
        let f = card_now(st).fields;
        assert_eq!((f["title"].as_str(), f["go"].as_str()), ("小王子（名家名人译）", "weread/reader?book=3300180150"));
        assert!(matches!(card_now(st).body, CardBody::Image { .. }));
    });
    assert_eq!(entries(&page_at("shelf").unwrap()).len(), 5);
    // 只问了这几个地方。没有往书架上加书的请求。
    let known = ["/web/shelf/sync", "/web/search/global", "/web/book/chapterInfos", "/web/book/getProgress", "/web/reader/", "/web/book/chapter/e_", "/web/book/read", "https://cdn.example/cover/"];
    for r in net::test::log() {
        let u = url_of(&r).replace(BASE, "");
        assert!(known.iter().any(|k| u.starts_with(k)), "没想到的请求 {u}");
    }
    // 重启、断网：存着的那一章还能读。介绍页只剩书名和作者，上一层是书架。
    net::test::set(|_| bail!("断网了"));
    restart();
    assert!(long_text(&page_at(FOUND_READER).unwrap()).is_some());
    let p = page_at("book?id=3300180150").unwrap();
    assert!(p.lines().contains(&"小王子（名家名人译）".to_string()) && p.lines().contains(&"（图：《小王子（名家名人译）》的封面）".to_string()));
    assert_eq!(p.parent.as_deref(), Some("shelf"));
    // 按编号再打开：不用再搜。按书名只找书架上的。
    assert_eq!(call_cap("weread.open", json!({ "book": FOUND }))["isError"], false);
    assert_eq!(call_cap("weread.open", json!({ "book": "小王子" }))["isError"], true);
    // 记的书多了，忘掉最旧的，它的位置和封面一起删。最近读的那本留着。
    with(|st| {
        st.saved.last = Some("old-1".into());
        for i in 0..OTHERS_MAX {
            let id = format!("new-{i}");
            st.search.books = vec![Found { id: id.clone(), title: id.clone(), ..Default::default() }];
            assert!(adopt(st, &id).is_some());
        }
        assert_eq!(st.saved.others.len(), OTHERS_MAX);
        assert!(book_of(st, FOUND).is_none() && !st.saved.books.contains_key(FOUND));
    });
    assert!(host::data_read(&cover_key(FOUND)).is_none());
    // 退出登录：记的书也删。
    assert_eq!(call_cap("weread.logout", json!({}))["isError"], false);
    with(|st| assert!(st.saved.others.is_empty() && st.search.books.is_empty()));
}

/// 阅读页交给系统的「下载」那两样：(那一行的字, 按钮的字和它调的能力)。
fn keep_handed(p: &Page) -> (Option<String>, Option<(String, Option<Do>)>) {
    let mut line = None;
    let mut button = None;
    for n in &p.handed[2..] {
        match n {
            Node::Progress { label, .. } => line = label.clone(),
            Node::Button { label, then, .. } => button = Some((label.clone(), then.clone())),
            _ => {}
        }
    }
    (line, button)
}

/// 下载的定时器到了几次，每次把请求的结果都送进去。
fn keep_ticks(n: usize) {
    for _ in 0..n {
        timer("keep");
        pump();
    }
}

fn kept_files() -> usize {
    CHAPTERS.iter().filter(|(uid, _)| host::data_read(&chapter_key(BOOK, *uid)).is_some()).count()
}

fn reads() -> usize {
    net::test::log().iter().filter(|r| url_of(r).ends_with("/web/book/read")).count()
}

#[test]
fn download_keeps_every_chapter_and_the_book_reads_without_network() {
    let _g = fresh();
    net::test::set(good_server());
    open_the_book();
    // 没下载时，系统栏里有「下载整本书」。
    let (line, button) = keep_handed(&page_at(READER).unwrap());
    assert_eq!(line, None);
    assert_eq!(button, Some(("下载整本书".to_string(), Some(Do::call("weread.download", json!({ "book": BOOK }))))));
    assert_eq!(reads(), 1);
    // 点了：开始下。读着的那一章已经有了。
    let r = call_cap("weread.download", json!({ "book": BOOK }));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(keep_handed(&page_at(READER).unwrap()).0.as_deref(), Some("在下载 1/12 篇"));
    assert!(entries(&page_at("shelf").unwrap())[0].note.as_deref().unwrap().ends_with(" · 在下载"));
    // 一章一章取，两章之间等定时器。
    pump();
    assert_eq!(kept_files(), 2);
    keep_ticks(20);
    assert_eq!(kept_files(), 12);
    let (line, button) = keep_handed(&page_at(READER).unwrap());
    assert_eq!(line.as_deref(), Some("下载了 12 篇，没网也能读"));
    assert_eq!(button.unwrap().0, "删除下载");
    assert!(entries(&page_at("shelf").unwrap())[0].note.as_deref().unwrap().ends_with(" · 已下载"));
    // 下载不报进度，不换页。
    assert_eq!(reads(), 1);
    assert_eq!(long_text(&page_at(READER).unwrap()).unwrap().0, "124");
    // 下完了不再取。
    let before = net::test::log().len();
    keep_ticks(3);
    assert_eq!(net::test::log().len(), before);

    // 断网、重启：哪一章都不用等。
    net::test::set(|_| bail!("断网了"));
    restart();
    assert_eq!(call_cap("weread.chapter", json!({ "book": BOOK, "to": "129" }))["isError"], false);
    let p = last_page();
    assert!(p.state.is_normal());
    assert_eq!(long_text(&p).unwrap().0, "129");
    // 翻屏照常存位置。上报要的值取不到，不报，不出错。
    event(json!({ "kind": "position", "page": READER, "name": "129", "para": 1, "ch": 0, "end_para": 1, "end_ch": 3 }));
    assert_eq!(with(|st| st.saved.books[BOOK].para), 1);

    // 网好了：读下载的章时取一次阅读页，把进度报上去。同一章只取一次。
    net::test::set(good_server());
    event(json!({ "kind": "position", "page": READER, "name": "129", "para": 1, "ch": 2, "end_para": 1, "end_ch": 5 }));
    pump();
    assert_eq!(reads(), 0, "这一章刚才断网时取过一次了");
    restart();
    event(json!({ "kind": "position", "page": READER, "name": "129", "para": 1, "ch": 2, "end_para": 1, "end_ch": 5 }));
    pump();
    assert_eq!(reads(), 1);
    let pages_read: Vec<String> = net::test::log().iter().map(url_of).filter(|u| u.contains("/web/reader/")).collect();
    assert_eq!(pages_read.len(), 1);

    // 删除下载：书还在，系统栏里又是「下载整本书」。正文留着，和没下载的书一样多了才删。
    let r = call_cap("weread.undownload", json!({ "book": "朝花夕拾" }));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(keep_handed(&page_at(READER).unwrap()).1.unwrap().0, "下载整本书");
    assert!(!entries(&page_at("shelf").unwrap())[0].note.as_deref().unwrap().contains("下载"));
    assert_eq!(call_cap("weread.undownload", json!({ "book": BOOK }))["isError"], true);
}

#[test]
fn download_waits_for_the_network_skips_chapters_it_cannot_get_and_lets_reading_go_first() {
    let _g = fresh();
    let inner = good_server();
    let blocked = Arc::new(StdMutex::new(false));
    let b2 = blocked.clone();
    // 第 9 篇（琐记）读不了：像没买的章，分片回空的。
    net::test::set(move |req: &Value| {
        if *b2.lock().unwrap() {
            bail!("断网了");
        }
        let url = url_of(req);
        if url.ends_with("/web/book/chapter/e_0") && body_of(req)["c"].as_str() == Some(proto::e("126").as_str()) {
            return Ok(Reply { status: 200, headers: vec![], body: b"{}".to_vec() });
        }
        inner(req)
    });
    open_the_book();
    assert_eq!(call_cap("weread.download", json!({ "book": BOOK }))["isError"], false);
    // 下载在取第 1 篇时，人去最后一篇：读的先取。
    went();
    assert_eq!(call_cap("weread.chapter", json!({ "book": BOOK, "to": "129" }))["isError"], false);
    assert!(waiting(&last_page()).is_some());
    pump();
    let p = last_page();
    assert_eq!(long_text(&p).unwrap().0, "129");
    // 断网：停下，说为什么。
    *blocked.lock().unwrap() = true;
    keep_ticks(1);
    assert_eq!(keep_handed(&page_at(READER).unwrap()).0.as_deref(), Some("没网，停在 2/12 篇"));
    // 网好了，定时器到了接着下。读不了的那一章跳过。
    *blocked.lock().unwrap() = false;
    keep_ticks(20);
    assert_eq!(keep_handed(&page_at(READER).unwrap()).0.as_deref(), Some("下载了 11 篇，1 篇取不到"));
    assert_eq!(kept_files(), 11);
    // 读不了的那一章，人去读时照常报出错。
    assert_eq!(call_cap("weread.chapter", json!({ "book": BOOK, "to": "126" }))["isError"], false);
    pump();
    assert!(failed(&last_page()).unwrap().contains("读不了"));
}

#[test]
fn download_stops_for_good_when_the_server_says_too_fast() {
    let _g = fresh();
    let inner = good_server();
    let limited = Arc::new(StdMutex::new(false));
    let l2 = limited.clone();
    net::test::set(move |req: &Value| {
        if *l2.lock().unwrap() {
            return Ok(Reply { status: 499, headers: vec![], body: br#"{"errCode":-2014,"errMsg":"x"}"#.to_vec() });
        }
        inner(req)
    });
    open_the_book();
    assert_eq!(call_cap("weread.download", json!({ "book": BOOK }))["isError"], false);
    pump();
    *limited.lock().unwrap() = true;
    keep_ticks(1);
    let p = page_at(READER).unwrap();
    assert_eq!(keep_handed(&p).0.as_deref(), Some("微信读书说太勤，停在 2/12 篇"));
    assert!(p.handed.contains(&Node::action("接着下载", "weread.download", json!({ "book": BOOK }))));
    // 不自己再试：定时器到了也不问服务端。
    let before = net::test::log().len();
    keep_ticks(5);
    assert_eq!(net::test::log().len(), before);
    // 人点「接着下载」：五分钟过了，从停下的地方接着下。
    *limited.lock().unwrap() = false;
    with(|st| st.cool_until = 0);
    assert_eq!(call_cap("weread.download", json!({ "book": BOOK }))["isError"], false);
    pump();
    keep_ticks(20);
    assert_eq!(keep_handed(&page_at(READER).unwrap()).0.as_deref(), Some("下载了 12 篇，没网也能读"));
}

#[test]
fn downloaded_chapters_are_not_dropped_with_the_old_ones() {
    let _g = fresh();
    net::test::set(good_server());
    open_the_book();
    assert_eq!(call_cap("weread.download", json!({ "book": BOOK }))["isError"], false);
    pump();
    keep_ticks(20);
    // 别的书读了很多章：只删没下载的。
    with(|st| {
        for i in 0..(KEEP_CHAPTERS + 5) {
            let key = chapter_key("100", i as i64);
            host::data_write(&key, b"x").unwrap();
            st.saved.cached.push(key);
        }
        evict(st);
        assert_eq!(st.saved.cached.len(), KEEP_CHAPTERS + 12);
    });
    assert_eq!(kept_files(), 12);
    // 退出登录：下载也删掉。
    assert_eq!(call_cap("weread.logout", json!({}))["isError"], false);
    assert_eq!(kept_files(), 0);
    with(|st| assert!(st.saved.kept.is_empty()));
}

#[test]
fn old_data_moves_to_per_book_positions() {
    let _g = fresh();
    // 旧数据：只记一本书，位置是这一章的第几个字，还有一行几个字、一屏几行。
    let chapters: Vec<Value> = CHAPTERS.iter().enumerate().map(|(i, (uid, t))| json!({ "uid": uid, "idx": i + 1, "title": t })).collect();
    let book = json!({ "id": BOOK, "title": "朝花夕拾", "author": "鲁迅" });
    let first = GARDEN[0].chars().count();
    let old = json!({
        "cookies": { "wr_vid": "7788", "wr_skey": "SKEY1" },
        "shelf": [book],
        "reading": { "book": book, "chapters": chapters, "at": 6, "offset": first + 12 },
        "cols": 17, "rows": 15, "cached": ["c-43208843-124.txt"]
    });
    host::data_write("state.json", &serde_json::to_vec(&old).unwrap()).unwrap();
    host::data_write("c-43208843-124.txt", GARDEN.join("\n").as_bytes()).unwrap();
    net::test::set(|_| bail!("断网了"));
    restart();
    // 字数换成段和字。
    let (name, _, para, ch, ..) = long_text(&page_at(READER).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("124", 1, 12));
    with(|st| assert_eq!(card_now(st).fields["title"], "朝花夕拾"));
    // 换不了的（字数比这一章长）落在最后一段的开头，不崩。
    assert_eq!(locate(&GARDEN.map(String::from), 99_999), (2, 0));
    assert_eq!(locate(&[], 5), (0, 0));
    // 那一章没存着：照常去取，取不到报出错。
    host::data_delete("c-43208843-124.txt").unwrap();
    assert!(waiting(&page_at(READER).unwrap()).is_some());
    pump();
    assert!(failed(&last_page()).is_some());
}

#[test]
fn last_read_time_is_written_for_people() {
    let day = 86_400;
    let off = 8 * 3600;
    // 2026-11-29 22:40 北京时间。
    let now = 1_795_910_400 + 14 * 3600 + 40 * 60;
    assert_eq!(when_text(now, now, off), "今天 22:40");
    assert_eq!(when_text(now - day, now, off), "昨天 22:40");
    assert_eq!(when_text(now - 9 * day, now, off), "11月20日");
    assert_eq!(month_day(0), (1, 1));
    assert_eq!(month_day(59), (3, 1));
    assert_eq!((read_note(0), read_note(81), read_note(100)), ("还没读".to_string(), "读了 81%".to_string(), "读完了".to_string()));
}

/// 把每一页和家上的卡各存一份 JSON，给系统画成图看（docs/weread.md「看排版」）。
/// `WEREAD_DUMP=目录 cargo test -p weread dump_pages_for_layout_check`
#[test]
fn dump_pages_for_layout_check() {
    let Ok(dir) = std::env::var("WEREAD_DUMP") else {
        return;
    };
    let _g = fresh();
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, v: Value| std::fs::write(format!("{dir}/{name}.json"), serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let dump = |name: &str, mut page: Page| {
        page.from = APP.into();
        write(name, json!({ "page": page }));
    };
    let card = |name: &str, c: Card| write(name, serde_json::to_value(c.with_from(APP)).unwrap());
    net::test::set(login_server(Arc::new(StdMutex::new(0))));
    with(|st| card("card-now-out", card_now(st)));
    page_at("login");
    timer("login_begin");
    dump("login", last_page());
    for _ in 0..3 {
        timer("login");
        pump();
    }
    dump("reader-waiting", page_at(READER).unwrap());
    pump();
    position("124", 0, 0, 2, 47);
    dump("reader", page_at(READER).unwrap());
    dump("shelf", page_at("shelf").unwrap());
    dump("toc", page_at("toc?book=43208843").unwrap());
    dump("search", page_at("search").unwrap());
    dump("found-waiting", page_at("found?q=xiaowangzi").unwrap());
    pump();
    dump("found", page_at("found?q=xiaowangzi").unwrap());
    dump("book", page_at(FOUND_BOOK).unwrap());
    with(|st| {
        card("card-now", card_now(st));
        card("card-recent", card_recent(st));
    });
    // 《呐喊》：断了网，取不到。
    net::test::set(|_| bail!("断网了"));
    page_at("reader?book=100");
    pump();
    dump("reader-failed", last_page());
}

/// 给假的服务端（tools/fake_server.py）出数据：书架、目录、阅读页、三章编好的分片。
/// 正文是真实的长度（一章两万字左右），在虚拟机里量解码要多久用。
/// `WEREAD_FIXTURES=目录 cargo test -p weread dump_fixtures_for_fake_server`
#[test]
fn dump_fixtures_for_fake_server() {
    let Ok(dir) = std::env::var("WEREAD_FIXTURES") else {
        return;
    };
    let w = |name: &str, body: &[u8]| std::fs::write(format!("{dir}/{name}"), body).unwrap();
    let j = |v: Value| serde_json::to_vec(&v).unwrap();
    w(
        "shelf.json",
        &j(json!({ "books": [
        { "bookId": BOOK, "title": "测试用的长篇", "author": "假的服务端", "readUpdateTime": 9 },
        { "bookId": "100", "title": "另一本书", "author": "某人", "readUpdateTime": 5 },
        { "bookId": "101", "title": "读完的书", "author": "某人", "readUpdateTime": 3, "finishReading": 1 },
        { "bookId": "102", "title": "没读的书", "author": "某人", "readUpdateTime": 0 }
    ], "bookProgress": [
        { "bookId": BOOK, "progress": 1, "updateTime": 9 },
        { "bookId": "100", "progress": 81, "updateTime": 5 }
    ] })),
    );
    let uids = [2i64, 119, 120];
    let titles = ["第一章 开头", "第二章 后来", "第三章 结尾"];
    w(
        "chapters.json",
        &j(
            json!({ "data": [{ "bookId": BOOK, "updated": uids.iter().zip(titles).enumerate().map(|(i, (u, t))| json!({ "chapterUid": u, "chapterIdx": i + 1, "title": t })).collect::<Vec<_>>() }] }),
        ),
    );
    w(
        "progress.json",
        &j(
            json!({ "book": { "chapterUid": 2, "chapterIdx": 1, "chapterOffset": 0, "progress": 1 } }),
        ),
    );
    // 搜索：第一次 4 本，说后面还有；带 maxIdx 的第二次 2 本。假的服务端不给封面。
    w("search.json", &j(search_json(false, false)));
    w("search-more.json", &j(search_json(true, false)));
    w("reader.html", br#"<html><script>window.__INITIAL_STATE__={"reader":{"psvts":"abc123ps","pclts":"x","token":"tok9"}};(function(){})()</script></html>"#);
    let sentence = [
        "天色暗下来的时候，他把书合上，放在窗台上。",
        "远处有人在喊一个名字，喊了三遍，没有人答应。",
        "“你到底想说什么？”她问。他没有回答，只是看着屏上的字一行一行地出现。",
        "这块电子纸刷新得很慢，可是字很清楚，像印在纸上一样。",
    ];
    let mut map = serde_json::Map::new();
    for (n, (uid, title)) in uids.iter().zip(titles).enumerate() {
        let mut x = format!("<html><head><title>{title}</title><style>p{{text-indent:2em}}</style></head><body><h1>{title}</h1>");
        for p in 0..160 {
            x.push_str("<p>");
            for s in 0..3 {
                x.push_str(sentence[(p + s + n) % sentence.len()]);
            }
            x.push_str(&format!("（第 {} 段）</p>", p + 1));
        }
        x.push_str("</body></html>");
        let whole = proto::encode(&x);
        let enc = &whole[32..];
        let (a, rest) = enc.split_at(enc.len() / 3);
        let (m, z) = rest.split_at(rest.len() / 2);
        for (name, part) in [("e_0", a), ("e_1", m), ("e_3", z)] {
            w(
                &format!("shard-{uid}-{name}.txt"),
                format!(
                    "{}{}",
                    format!("{:x}", md5::compute(part.as_bytes())).to_uppercase(),
                    part
                )
                .as_bytes(),
            );
        }
        map.insert(proto::e(&uid.to_string()), json!(uid));
    }
    // 请求体里的 c 是散列过的章编号：给服务端一张对照表。
    w("chapter-ids.json", &j(Value::Object(map)));
}
