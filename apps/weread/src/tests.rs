//! 整条路的测试：假的服务端照微信读书网页版的样子回。

use super::*;
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};

static SERIAL: StdMutex<()> = StdMutex::new(());

/// 测试共用一份全局状态，所以一个一个跑，每个从干净的开始。
fn fresh() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    host::test::reset();
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    g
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

fn pump() {
    for ev in net::test::take_events() {
        on_event(&ev);
    }
}

fn act(key: &str) {
    on_event(&json!({ "kind": "action", "key": key, "card": PAGE }));
    // 「登录」先换页，真去取编号放在定时器里：测试里让它马上到点。
    if key == "login" {
        on_event(&json!({ "kind": "timer", "tag": "login_begin" }));
    }
}

fn tap_item(k: &str) {
    on_event(&json!({ "kind": "action", "key": "item", "item": k, "card": PAGE }));
    // 开书先换成「稍等」的页，真去取放在定时器里：测试里让它马上到点。
    if k.starts_with("book:") {
        assert!(page_text().contains("稍等"));
        on_event(&json!({ "kind": "timer", "tag": "open" }));
    }
}

fn last_page() -> Page {
    host::test::pages().last().cloned().expect("app 没交页")
}

fn page_text() -> String {
    last_page().lines().join("\n")
}

const CHAPTER_1: &str = "<html><head><title>x</title></head><body><h1>第一章 开头</h1><p>这是第一段。</p><p>这是第二段，长一点，为了分页。</p></body></html>";

/// 一个听话的服务端：登录了的请求都给，章节正文按真的格式编。
fn server(skey: Arc<StdMutex<String>>) -> impl Fn(&Value) -> Result<Reply> + Send + 'static {
    move |req| {
        let url = url_of(req);
        let path = url.strip_prefix(BASE).unwrap_or(&url).to_string();
        let cookie = header(req, "Cookie");
        let good = format!("wr_skey={}", skey.lock().unwrap());
        let authed = cookie.contains(&good) && cookie.contains("wr_vid=7788");
        let out = |v: Value| Ok(net::test::json_reply(v));
        if path.starts_with("/web/login/renewal") {
            *skey.lock().unwrap() = "SKEY2".into();
            let mut r = net::test::json_reply(json!({ "succ": 1 }));
            r.headers.push((
                "set-cookie".into(),
                "wr_skey=SKEY2; Path=/; Domain=.weread.qq.com; HttpOnly".into(),
            ));
            return Ok(r);
        }
        if path.starts_with("/web/") && !authed {
            return out(json!({ "errCode": -2012, "errMsg": "登录超时" }));
        }
        if path.starts_with("/web/shelf/sync") {
            return out(json!({
                "books": [
                    { "bookId": "100", "title": "旧书", "author": "甲", "readUpdateTime": 5 },
                    { "bookId": "43208843", "title": "新书", "author": "乙", "readUpdateTime": 9 }
                ],
                "bookProgress": []
            }));
        }
        if path.starts_with("/web/book/chapterInfos") {
            assert_eq!(body_of(req)["bookIds"][0], "43208843");
            return out(json!({ "data": [{ "bookId": "43208843", "updated": [
                { "chapterUid": 2, "chapterIdx": 1, "title": "第一章 开头" },
                { "chapterUid": 119, "chapterIdx": 2, "title": "第二章 后来" }
            ] }] }));
        }
        if path.starts_with("/web/book/getProgress") {
            return out(
                json!({ "book": { "chapterUid": 2, "chapterIdx": 1, "chapterOffset": 0, "progress": 1 } }),
            );
        }
        if path.starts_with("/web/reader/") {
            // 地址是散列过的编号：书 k 章。
            assert!(
                path == format!("/web/reader/{}k{}", proto::e("43208843"), proto::e("2"))
                    || path == format!("/web/reader/{}k{}", proto::e("43208843"), proto::e("119")),
                "{path}"
            );
            return Ok(Reply { status: 200, headers: vec![], body: br#"<html><script>window.__INITIAL_STATE__={"reader":{"psvts":"abc123ps","pclts":"x","token":"tok9"}};(function(){})()</script></html>"#.to_vec() });
        }
        if let Some(name) = path.strip_prefix("/web/book/chapter/") {
            let b = body_of(req);
            // 签名要对：照请求体的字段重算一遍。
            let fields: Vec<(&str, String)> =
                ["b", "c", "r", "st", "ct", "ps", "pc", "sc", "prevChapter"]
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
            assert_eq!(
                b["s"].as_str().unwrap(),
                proto::sign(&proto::sorted_query(&fields)),
                "签名不对"
            );
            assert_eq!(b["ps"], "abc123ps");
            assert_eq!(b["pc"].as_str().unwrap(), proto::e(&b["ct"].to_string()));
            assert_eq!(b["b"].as_str().unwrap(), proto::e("43208843"));
            let text = if b["c"].as_str() == Some(proto::e("2").as_str()) {
                CHAPTER_1.to_string()
            } else {
                "<html><body><p>第二章的正文。</p></body></html>".to_string()
            };
            // 整章编好，切成三段，每段带自己的 MD5 头。
            let whole = proto::encode(&text);
            let enc = &whole[32..];
            let (a, rest) = enc.split_at(enc.len() / 3);
            let (m, z) = rest.split_at(rest.len() / 2);
            let part = match name {
                "e_0" => a,
                "e_1" => m,
                "e_3" => z,
                other => panic!("没想到的分片 {other}"),
            };
            let shard = format!(
                "{}{}",
                format!("{:x}", md5::compute(part.as_bytes())).to_uppercase(),
                part
            );
            return Ok(Reply {
                status: 200,
                headers: vec![],
                body: shard.into_bytes(),
            });
        }
        if path.starts_with("/web/book/read") {
            return out(json!({ "succ": 1 }));
        }
        out(json!({}))
    }
}

fn log_in_directly() {
    with(|st| {
        st.saved.cookies.insert("wr_vid".into(), "7788".into());
        st.saved.cookies.insert("wr_skey".into(), "SKEY1".into());
        st.saved.cookies.insert("wr_rt".into(), "RT".into());
        st.saved.skey_at = now();
    });
}

#[test]
fn scan_login_then_shelf() {
    let _g = fresh();
    let polls = Arc::new(StdMutex::new(0));
    let skey = Arc::new(StdMutex::new("SKEY1".to_string()));
    let inner = server(skey);
    let p2 = polls.clone();
    net::test::set(move |req| {
        let url = url_of(req);
        if url.ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(json!({ "uid": "uid-1234" })));
        }
        if url.contains("/api/auth/getLoginInfo") {
            assert!(url.contains("uid=uid-1234"));
            let mut n = p2.lock().unwrap();
            *n += 1;
            return Ok(net::test::json_reply(if *n < 3 {
                json!({ "succeed": false, "logicCode": "WAIT" })
            } else {
                json!({ "succeed": true, "webLoginVid": 7788, "accessToken": "SKEY1", "refreshToken": "R/T=" })
            }));
        }
        inner(req)
    });
    first_page();
    assert!(page_text().contains("还没登录"));
    act("login");
    assert!(page_text().contains("用微信扫二维码"));
    // 定时器到点一次，问一次。
    for _ in 0..3 {
        on_event(&json!({ "kind": "timer", "tag": "login" }));
        pump();
    }
    assert_eq!(*polls.lock().unwrap(), 3);
    let text = page_text();
    assert!(text.contains("书架") && text.contains("新书"), "{text}");
    // 最近读的在前。
    assert!(text.find("新书").unwrap() < text.find("旧书").unwrap());
    with(|st| {
        assert_eq!(st.saved.cookies["wr_vid"], "7788");
        assert_eq!(st.saved.cookies["wr_rt"], "R%2FT%3D");
        assert!(st.saved.cookies.contains_key("wr_fp"));
        assert!(st.login.is_none());
    });
    // 存下来了：重新起来还是登录着的。
    *STATE.lock().unwrap() = None;
    with(|st| assert!(logged_in(st)));
}

#[test]
fn verification_code_is_typed_on_the_page() {
    let _g = fresh();
    let seen = Arc::new(StdMutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    let inner = server(Arc::new(StdMutex::new("SKEY1".to_string())));
    net::test::set(move |req| {
        let url = url_of(req);
        if url.ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(json!({ "uid": "u" })));
        }
        if url.contains("/api/auth/getLoginInfo") {
            let otp = url.rsplit("otp=").next().unwrap_or("").to_string();
            s2.lock().unwrap().push(otp.clone());
            return Ok(net::test::json_reply(match otp.as_str() {
                "" => json!({ "succeed": false, "logicCode": "NEED_OTP" }),
                "1234" => {
                    json!({ "succeed": true, "webLoginVid": "7788", "accessToken": "SKEY1", "refreshToken": "RT" })
                }
                _ => json!({ "succeed": false, "logicCode": "OTP_NOT_MATCH" }),
            }));
        }
        inner(req)
    });
    first_page();
    act("login");
    on_event(&json!({ "kind": "timer", "tag": "login" }));
    pump();
    assert!(page_text().contains("四位的验证码"));
    for d in ["d9", "d9", "d9", "otp_del", "d9", "d9"] {
        act(d);
    }
    on_event(&json!({ "kind": "timer", "tag": "login" }));
    pump();
    assert!(page_text().contains("验证码不对"));
    for d in ["d1", "d2", "d3", "d4"] {
        act(d);
    }
    on_event(&json!({ "kind": "timer", "tag": "login" }));
    pump();
    assert!(page_text().contains("新书"));
    assert_eq!(*seen.lock().unwrap(), ["", "9999", "1234"]);
}

#[test]
fn open_a_book_read_and_turn_pages() {
    let _g = fresh();
    net::test::set(server(Arc::new(StdMutex::new("SKEY1".to_string()))));
    log_in_directly();
    with(|st| {
        st.saved.cols = 6;
        st.saved.rows = 4;
    });
    act("shelf");
    tap_item("book:43208843");
    let text = page_text();
    assert!(
        text.contains("第一章 开头") && text.contains("这章第 1 页"),
        "{text}"
    );
    assert!(!text.contains("<p>"));
    // 一页放不下整章：翻下去能把字都看到，再翻到第二章。
    let mut all = text.clone();
    for _ in 0..12 {
        act("next");
        all.push_str(&page_text());
    }
    assert!(
        all.contains("这是第一段。") && all.contains("为了分页") && all.contains("第二章的正文。"),
        "{all}"
    );
    // 到头了没有「下一页」。
    assert!(!last_page().buttons().iter().any(|(_, k)| k == "next"));
    // 往回翻回到第一章的最后一页。
    for _ in 0..3 {
        act("prev");
    }
    assert!(page_text().contains("第 1 章"));
    // 正文存下了，进度报过。
    assert!(host::data_read(&chapter_key("43208843", 2)).is_some());
    let reads: Vec<Value> = net::test::log()
        .into_iter()
        .filter(|r| url_of(r).ends_with("/web/book/read"))
        .collect();
    assert!(!reads.is_empty());
    let b = body_of(&reads[0]);
    assert_eq!(b["b"].as_str().unwrap(), proto::e("43208843"));
    assert_eq!(b["appId"].as_str().unwrap(), proto::app_id(proto::UA));
    assert!(b["s"].is_string() && b.get("rt").is_none());
    // 目录：点第二章。
    act("toc");
    assert!(page_text().contains("第二章 后来"));
    tap_item("ch:1");
    assert!(page_text().contains("第二章的正文。"));
    // 重新起来：不联网也接着读。
    net::test::set(|_| bail!("断网了"));
    *STATE.lock().unwrap() = None;
    first_page();
    assert!(page_text().contains("第二章的正文。"));
}

#[test]
fn expired_session_renews_once_and_goes_on() {
    let _g = fresh();
    // 服务端只认 SKEY0，手里的是过期的 SKEY1：第一次被拒，续期拿到 SKEY2，再来一次。
    let skey = Arc::new(StdMutex::new("SKEY0".to_string()));
    net::test::set(server(skey.clone()));
    log_in_directly();
    act("refresh");
    assert!(page_text().contains("新书"), "{}", page_text());
    with(|st| assert_eq!(st.saved.cookies["wr_skey"], "SKEY2"));
    let paths: Vec<String> = net::test::log()
        .iter()
        .map(|r| url_of(r).replace(BASE, ""))
        .collect();
    assert_eq!(
        paths,
        ["/web/shelf/sync", "/web/login/renewal", "/web/shelf/sync"]
    );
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
    act("refresh");
    assert!(page_text().contains("太勤了"));
    assert_eq!(net::test::log().len(), 1);
}

#[test]
fn capabilities_are_declared_under_the_app_name() {
    let _g = fresh();
    for spec in [Shelf.spec(), Open.spec(), Turn.spec()] {
        assert!(spec.name.starts_with("weread."));
    }
    // 没登录时说清楚要做什么。
    net::test::set(|_| bail!("不该联网"));
    let e = Shelf.call(json!({})).unwrap_err().to_string();
    assert!(e.contains("还没登录"));
}

/// 把几页存成 JSON，给 qingos 的 qscreen 画成图看排版（docs/weread.md「看排版」）。
/// `WEREAD_DUMP=目录 cargo test -p weread dump_pages_for_layout_check`
#[test]
fn dump_pages_for_layout_check() {
    let Ok(dir) = std::env::var("WEREAD_DUMP") else {
        return;
    };
    let _g = fresh();
    let long = format!(
        "<html><body><h1>第一章 开头</h1>{}</body></html>",
        (0..30).map(|i| format!("<p>这是第{i}段。微信读书的正文在电子纸上要排得满而不挤，一行放多少个字、一页放多少行，都要在真设备上调。Kindle Paperwhite 的屏是 758 乘 1024。</p>")).collect::<String>()
    );
    let inner = server(Arc::new(StdMutex::new("SKEY1".to_string())));
    net::test::set(move |req| {
        let url = url_of(req);
        if url.ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(
                json!({ "uid": "0f8fad5b-d9cb-469f-a165-70867728950e" }),
            ));
        }
        if url.contains("/web/book/chapter/") {
            let whole = proto::encode(&long);
            let enc = &whole[32..];
            let (a, rest) = enc.split_at(enc.len() / 3);
            let (m, z) = rest.split_at(rest.len() / 2);
            let part = if url.ends_with("e_0") {
                a
            } else if url.ends_with("e_1") {
                m
            } else {
                z
            };
            return Ok(Reply {
                status: 200,
                headers: vec![],
                body: format!(
                    "{}{}",
                    format!("{:x}", md5::compute(part.as_bytes())).to_uppercase(),
                    part
                )
                .into_bytes(),
            });
        }
        inner(req)
    });
    let dump = |name: &str, card: Option<Value>| {
        let mut page = last_page();
        page.from = "weread".into();
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_vec(&json!({ "page": page, "card": card })).unwrap(),
        )
        .unwrap();
    };
    first_page();
    dump("1-welcome", None);
    act("login");
    let png = qr::png(
        &format!("{BASE}/web/confirm?uid=0f8fad5b-d9cb-469f-a165-70867728950e"),
        8,
        4,
    )
    .unwrap();
    let card = Card::image(
        "微信读书登录",
        "image/png",
        &png,
        Some("用微信扫这个码，在手机上点确认".into()),
        "",
    )
    .with_from("weread")
    .with_ref("qr")
    .with_actions(&[("login", "换新码")]);
    std::fs::write(format!("{dir}/qr.png"), &png).unwrap();
    dump("2-login", Some(serde_json::to_value(&card).unwrap()));
    with(|st| {
        st.view = View::Otp {
            note: String::new(),
        }
    });
    with(|st| show(st));
    dump("3-otp", None);
    log_in_directly();
    with(|st| st.login = None);
    act("refresh");
    dump("4-shelf", None);
    tap_item("book:43208843");
    act("next");
    dump("5-reader", None);
    act("toc");
    dump("6-toc", None);
    act("format");
    dump("7-format", None);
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
        { "bookId": "43208843", "title": "测试用的长篇", "author": "假的服务端", "readUpdateTime": 9 },
        { "bookId": "100", "title": "另一本书", "author": "某人", "readUpdateTime": 5 }
    ], "bookProgress": [] })),
    );
    let uids = [2i64, 119, 120];
    let titles = ["第一章 开头", "第二章 后来", "第三章 结尾"];
    w(
        "chapters.json",
        &j(
            json!({ "data": [{ "bookId": "43208843", "updated": uids.iter().zip(titles).enumerate().map(|(i, (u, t))| json!({ "chapterUid": u, "chapterIdx": i + 1, "title": t })).collect::<Vec<_>>() }] }),
        ),
    );
    w(
        "progress.json",
        &j(
            json!({ "book": { "chapterUid": 2, "chapterIdx": 1, "chapterOffset": 0, "progress": 1 } }),
        ),
    );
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

#[test]
fn expired_qr_tells_the_person_and_offers_a_new_one() {
    let _g = fresh();
    net::test::set(move |req| {
        let url = url_of(req);
        if url.ends_with("/api/auth/getLoginUid") {
            return Ok(net::test::json_reply(json!({ "uid": "uid-1234" })));
        }
        Ok(net::test::json_reply(json!({ "succeed": false, "logicCode": "WAIT" })))
    });
    first_page();
    act("login");
    assert!(page_text().contains("用微信扫二维码"));
    // 问服务端的那条线没有回音时，过期的定时器自己到点。
    on_event(&json!({ "kind": "timer", "tag": "login_deadline" }));
    let text = page_text();
    assert!(text.contains("二维码过期了"), "{text}");
    with(|st| assert!(st.login.is_none()));
    // 页上有「登录」：点了出新码。
    act("login");
    assert!(page_text().contains("用微信扫二维码"));
    with(|st| assert!(st.login.is_some()));
    // 过期以后晚到的定时器不再弄坏新的一轮。
    with(|st| st.login = None);
    on_event(&json!({ "kind": "timer", "tag": "login_deadline" }));
    assert!(!page_text().contains("二维码过期了"));
}

#[test]
fn a_failed_renewal_does_not_throw_away_a_login_that_still_works() {
    let _g = fresh();
    // 真机上碰到的：登录了一个多小时，先去续期，服务端回 -12013，可是原来的 wr_skey 还管用。
    let inner = server(Arc::new(StdMutex::new("SKEY1".to_string())));
    net::test::set(move |req| {
        if url_of(req).contains("/web/login/renewal") {
            return Ok(net::test::json_reply(json!({ "errCode": -12013, "errMsg": "微信登录授权已过期" })));
        }
        inner(req)
    });
    log_in_directly();
    with(|st| st.saved.skey_at = now() - 4000);
    act("refresh");
    assert!(page_text().contains("新书"), "{}", page_text());
    with(|st| assert_eq!(st.saved.cookies["wr_skey"], "SKEY1", "登录还在"));
}

#[test]
fn a_login_that_is_really_gone_asks_for_a_new_scan() {
    let _g = fresh();
    // 服务端不认手里的 wr_skey，续期也不成：这才清掉登录。
    let inner = server(Arc::new(StdMutex::new("SKEY0".to_string())));
    net::test::set(move |req| {
        if url_of(req).contains("/web/login/renewal") {
            return Ok(net::test::json_reply(json!({ "errCode": -12013, "errMsg": "微信登录授权已过期" })));
        }
        inner(req)
    });
    log_in_directly();
    act("refresh");
    assert!(page_text().contains("重新扫码"), "{}", page_text());
    with(|st| assert!(!st.saved.cookies.contains_key("wr_skey")));
}
