//! 整条路的测试：做一本假的书放进数据目录，照控制台传来的样子通知 app。
//! 测试像系统那样做事：要一页（`page_at`）、调能力（`call`）、送事件（`event`）。
//! 书里的字都是自己写的。

use super::*;
use host::test::{call as call_cap, event, page_at, pages, went};
use std::sync::{Mutex as StdMutex, MutexGuard};

static SERIAL: StdMutex<()> = StdMutex::new(());

/// 测试共用一份全局状态，所以一个一个跑，每个从干净的开始。
fn fresh() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    host::test::reset();
    restart();
    g
}

/// 像设备重启：内存里的状态没了，存着的数据还在。上次没收完的文件接着收完。
fn restart() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    qinit();
    settle();
}

fn importing() -> bool {
    with(|st| st.job.is_some())
}

fn import_step() {
    event(json!({ "kind": "timer", "tag": "import" }));
}

/// 收书是一步一步在定时器里做的：让定时器一直到点，直到收完。
fn settle() {
    for _ in 0..10_000 {
        if !importing() {
            return;
        }
        import_step();
    }
    panic!("收书一直没收完");
}

/// 照控制台的样子传一个文件：放进数据目录叫 in-<名字>，再发 file 事件。不等它收完。
fn send_file(name: &str, bytes: &[u8]) {
    let key = format!("in-{name}");
    host::data_write(&key, bytes).unwrap();
    event(json!({ "kind": "file", "name": key, "size": bytes.len() }));
}

fn upload(name: &str, bytes: &[u8]) {
    send_file(name, bytes);
    settle();
}

fn keys() -> Vec<String> {
    // timers.qapp.json 是 qapp 自己记定时器的，不算这个 app 的文件。
    let mut k: Vec<String> = host::data_list().into_iter().filter(|k| k != "timers.qapp.json").collect();
    k.sort();
    k
}

fn id_of(title: &str) -> String {
    with(|st| st.saved.shelf.iter().find(|b| b.title == title).map(|b| b.id.clone())).unwrap_or_else(|| panic!("书架上没有《{title}》"))
}

fn saved_book(id: &str) -> Book {
    with(|st| book_of(st, id)).expect("书架上有这本书")
}

fn failed(p: &Page) -> Option<&str> {
    match &p.state {
        PageState::Failed { text } => Some(text),
        _ => None,
    }
}

fn waiting(p: &Page) -> Option<&str> {
    match &p.state {
        PageState::Waiting { text } => Some(text),
        _ => None,
    }
}

/// 页里的长文字：(名字, 段落, 第几段, 第几个字, 标题, 往前, 往后)。
#[allow(clippy::type_complexity)]
fn long_text(p: &Page) -> Option<(String, Vec<String>, u32, u32, Option<String>, Option<Do>, Option<Do>)> {
    let Node::Col { items, .. } = &p.tree else { return None };
    items.iter().find_map(|n| match n {
        Node::LongText { name, paras, para, ch, title, before, after } => {
            Some((name.clone(), paras.clone(), *para, *ch, title.clone(), before.clone(), after.clone()))
        }
        _ => None,
    })
}

/// 页里的清单：(条目, 空着时的那句话, 量词)。
fn list(p: &Page) -> (Vec<Entry>, Option<String>, Option<String>) {
    fn find(n: &Node) -> Option<(Vec<Entry>, Option<String>, Option<String>)> {
        match n {
            Node::List { items, empty, unit, .. } => Some((items.clone(), empty.clone(), unit.clone())),
            Node::Col { items, .. } | Node::Row { items, .. } => items.iter().find_map(find),
            _ => None,
        }
    }
    find(&p.tree).expect("这一页有清单")
}

fn entries(p: &Page) -> Vec<Entry> {
    list(p).0
}

fn position(id: &str, name: &str, at: (u32, u32), end: (u32, u32)) {
    event(json!({ "kind": "position", "page": reader_addr(id), "name": name, "para": at.0, "ch": at.1, "end_para": end.0, "end_ch": end.1 }));
}

fn chapter(id: &str, to: &str) -> Value {
    call_cap("reader.chapter", json!({ "book": id, "to": to }))
}

// ───────────────────────── 假的书 ─────────────────────────

const TITLE: &str = "山里的一年 & 河边的事";

/// 一本自己写的小书：四章，每章三四段。
const STORY: [(&str, &[&str]); 4] = [
    (
        "第一章 春天",
        &[
            "三月底，山上的雪化了。溪水一天比一天响，早上推开门就听得见。",
            "我们在屋后翻了一块地，种了土豆和豌豆。土很硬，锄头下去只进去一半，一上午只翻了两垄。",
            "邻居老周送来一筐鸡蛋，说今年的雨水会好。他在这座山里住了四十年，他说的话多半是准的。",
            "到了四月，豌豆的苗出齐了，一排一排，像是有人拿尺子量过。",
        ],
    ),
    (
        "第二章 夏天",
        &[
            "夏天来得很快。六月的头一场雷雨过后，满山都是绿的。",
            "白天太热，我们改在清早和傍晚干活。中午就坐在廊下，喝茶，看云从山那边慢慢过来。",
            "R&D 部门的旧同事来住了三天，走的时候说还想再来。",
            "七月收了土豆，一共三筐。个头不大，煮着吃很面。",
        ],
    ),
    (
        "第三章 秋天",
        &[
            "九月，栗子熟了。早上去树下捡，露水把鞋打得透湿。",
            "老周教我们把栗子埋在沙里，说这样能放到过年。",
            "夜里凉了，要盖厚被子。窗外的虫声一天比一天少。",
        ],
    ),
    (
        "第四章 冬天",
        &[
            "十一月底下了第一场雪。路封了，邮差半个月才上来一次。",
            "我们把柴码在屋檐下，够烧到开春。",
            "晚上围着炉子读书，一本读完了再读一本。这一年就这样过去了。",
        ],
    ),
];

fn story(i: usize) -> Vec<String> {
    STORY[i].1.iter().map(|p| p.to_string()).collect()
}

fn xhtml(title: &str, paras: &[&str]) -> String {
    let body: String = paras.iter().map(|p| format!("<p>{}</p>", p.replace('&', "&amp;"))).collect();
    let h1 = if title.is_empty() { String::new() } else { format!("<h1>{title}</h1>") };
    format!("<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>不是正文</title><style>p{{color:red}}</style></head><body>{h1}{body}</body></html>")
}

/// 封面只有图；第一章分在两个文件里（目录里只有前一个）；第二章的文件名带空格和中文。
fn sample_epub(deflate: bool) -> Vec<u8> {
    let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>山里的一年 &amp; 河边的事</dc:title>
    <dc:creator opf:role="aut">林小满</dc:creator>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="cover" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1b" href="text/ch1b.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/%E7%AC%AC%E4%BA%8C%E7%AB%A0%20b.xhtml" media-type="application/xhtml+xml"/>
    <item id="c3" href="text/ch3.xhtml" media-type="application/xhtml+xml"/>
    <item id="c4" href="text/ch4.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="cover"/><itemref idref="c1"/><itemref idref="c1b"/><itemref idref="c2"/><itemref idref="c3"/><itemref idref="c4"/>
  </spine>
</package>"#;
    let ncx = r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>
<navPoint id="n1" playOrder="1"><navLabel><text>第一章 春天</text></navLabel><content src="text/ch1.xhtml#top"/></navPoint>
<navPoint id="n2" playOrder="2"><navLabel><text>第二章 夏天</text></navLabel><content src="text/%E7%AC%AC%E4%BA%8C%E7%AB%A0%20b.xhtml"/></navPoint>
<navPoint id="n3" playOrder="3"><navLabel><text>第三章 秋天</text></navLabel><content src="text/ch3.xhtml"/></navPoint>
<navPoint id="n4" playOrder="4"><navLabel><text>第四章 冬天</text></navLabel><content src="text/ch4.xhtml"/></navPoint>
</navMap></ncx>"#;
    let cover = r#"<html><body><img src="cover.jpg"/></body></html>"#;
    let ch1 = xhtml(STORY[0].0, &STORY[0].1[..3]);
    let ch1b = xhtml("", &STORY[0].1[3..]);
    let ch2 = xhtml(STORY[1].0, STORY[1].1);
    let ch3 = xhtml(STORY[2].0, STORY[2].1);
    let ch4 = xhtml(STORY[3].0, STORY[3].1);
    zip::make(
        &[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", container.as_bytes()),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/toc.ncx", ncx.as_bytes()),
            ("OEBPS/text/cover.xhtml", cover.as_bytes()),
            ("OEBPS/text/ch1.xhtml", ch1.as_bytes()),
            ("OEBPS/text/ch1b.xhtml", ch1b.as_bytes()),
            ("OEBPS/text/第二章 b.xhtml", ch2.as_bytes()),
            ("OEBPS/text/ch3.xhtml", ch3.as_bytes()),
            ("OEBPS/text/ch4.xhtml", ch4.as_bytes()),
        ],
        deflate,
    )
}

/// 一份有章名的 TXT，三章。
const RIVER: &str = "第一章 搬家\n我们是秋天搬到河边的。\n房子不大，窗户对着水。\n第二章 涨水\n第二年夏天，河水涨到了台阶下面。\n第三章 结冰\n冬天河面结了冰，孩子们在上面走。\n";

/// 一份没有章名的 TXT：只有一章。
const NOTE: &str = "这是一张便条，只有两段话。\n没有章名，也没有目录。\n";

/// 传进样书，回它的编号。
fn upload_story() -> String {
    upload("山里.epub", &sample_epub(true));
    id_of(TITLE)
}

// ───────────────────────── 页 ─────────────────────────

#[test]
fn entry_is_the_shelf_and_an_empty_shelf_says_how_to_add_books() {
    let _g = fresh();
    let p = page_at("").unwrap();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), ("shelf", "书架", None, false));
    assert!(p.state.is_normal());
    let (items, empty, unit) = list(&p);
    assert!(items.is_empty());
    let empty = empty.unwrap();
    assert!(empty.contains("控制台") && empty.contains("传文件") && empty.contains("EPUB"), "空书架上要说书怎么来：{empty}");
    assert_eq!(unit.as_deref(), Some("本"));
    assert!(matches!(p.tree, Node::List { look: ListLook::Rows, .. }), "书架是一个清单，一条一行");
    assert!(p.spoken.starts_with("书架上还没有书。"));
    assert!(p.buttons().is_empty(), "没有旧写法的按钮");
    // 没有这一页：不交。
    assert!(page_at("format").is_none());
}

#[test]
fn uploaded_books_land_on_the_shelf() {
    let _g = fresh();
    let id = upload_story();
    upload("《河边》.txt", &encoding_rs::GB18030.encode(RIVER).0);
    let river = id_of("河边");
    assert!(!keys().iter().any(|k| k.starts_with("in-")), "收完了原文件删掉：{:?}", keys());
    let mut want: Vec<String> = (0..4).map(|n| format!("{id}-{n:04}")).chain((0..3).map(|n| format!("{river}-{n:04}"))).collect();
    want.extend([format!("{id}-toc"), format!("{river}-toc"), "state.json".to_string()]);
    want.sort();
    assert_eq!(keys(), want);

    // 收完了，书架的页自己说变了。
    let p = pages().last().cloned().unwrap();
    assert_eq!(p.ref_, "shelf");
    let p2 = page_at("shelf").unwrap();
    assert_eq!(p.tree, p2.tree);
    assert!(p2.state.is_normal());
    let es = entries(&p2);
    assert_eq!(es.len(), 2);
    // 后收的在前。TXT 没有作者，不写第二行。
    assert_eq!((es[0].title.as_str(), es[0].sub.as_deref(), es[0].note.as_deref(), es[0].mark), ("河边", None, Some("还没读"), false));
    assert_eq!((es[1].title.as_str(), es[1].sub.as_deref(), es[1].note.as_deref(), es[1].mark), (TITLE, Some("林小满"), Some("还没读"), false));
    assert_eq!(es[1].then, Some(Do::go(format!("reader?book={id}"))));
    assert_eq!(es[0].then, Some(Do::go(reader_addr(&river))));
    assert_eq!(p2.spoken, "书架上有 2 本书。第一本是《河边》。");

    // GBK 的 TXT 读得出来。
    let (name, paras, .., title, before, after) = long_text(&page_at(&reader_addr(&river)).unwrap()).unwrap();
    assert_eq!((name.as_str(), title.as_deref()), ("1", Some("第一章 搬家")));
    assert_eq!(paras, ["我们是秋天搬到河边的。", "房子不大，窗户对着水。"]);
    assert!(before.is_none() && after.is_some());
}

#[test]
fn reader_page_hands_over_the_whole_chapter_as_long_text() {
    let _g = fresh();
    let id = upload_story();
    let addr = format!("reader?book={id}");
    let before_state = host::data_read("state.json");
    let p = page_at(&addr).unwrap();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), (addr.as_str(), TITLE, Some("shelf"), true));
    assert!(p.state.is_normal());
    let Node::Col { items, gap } = &p.tree else { panic!("阅读页是一列") };
    assert_eq!((items.len(), *gap), (2, Gap::None));
    let (name, paras, para, ch, title, before, after) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), para, ch, title.as_deref()), ("1", 0, 0, Some("第一章 春天")));
    // 章名不在段落里；目录里没名字的那个文件接在第一章后面；head 和 style 里的不要。
    assert_eq!(paras, story(0));
    assert_eq!(before, None, "第一章没有往前");
    assert_eq!(after, Some(Do::call("reader.chapter", json!({ "book": id, "to": "next" }))));
    // 页脚：左边章名，右边百分比。
    assert_eq!(p.lines()[p.lines().len() - 2..], ["第一章 春天".to_string(), "0%".to_string()]);
    // 交给系统的：目录、进度、删除。
    assert_eq!(p.handed.len(), 3);
    assert_eq!(p.handed[0], Node::link("目录", format!("toc?book={id}")));
    assert_eq!(p.handed[1], Node::progress(0.0).label("第 1 章，共 4 章"));
    assert_eq!(p.handed[2], Node::link("删除这本书", remove_addr(&id)));
    assert_eq!(p.spoken, format!("《{TITLE}》，第一章 春天，读了 0%。"));
    assert!(p.buttons().is_empty(), "没有旧写法的按钮");
    for word in ["上一页", "下一页", "书架", "稍等"] {
        assert!(!p.lines().join("\n").contains(word), "阅读页上不该有「{word}」");
    }
    // 去某一页不改变任何东西。
    assert_eq!(host::data_read("state.json"), before_state);
    assert!(with(|st| st.saved.reading.is_none()));
    assert!(went().is_empty());
}

#[test]
fn position_is_stored_as_reported_and_survives_a_restart() {
    let _g = fresh();
    upload("《河边》.txt", RIVER.as_bytes());
    let id = upload_story();
    let addr = reader_addr(&id);
    assert_eq!(chapter(&id, "2")["isError"], false);
    assert_eq!(saved_book(&id).pct, 25);
    page_at(&addr).unwrap();
    let n = pages().len();

    // 人翻了一屏：这一屏从第 1 段的第 9 个字开始，到第 2 段的开头结束。
    position(&id, "2", (1, 9), (2, 0));
    let b = saved_book(&id);
    assert_eq!((b.at, b.para, b.ch), (1, 1, 9));
    assert!((37..42).contains(&b.pct), "第 2 章读了一半多，一共 4 章：{}", b.pct);
    assert!(b.when > 0);
    // 这本书成了在读的，排到书架最前面。书架和阅读页各说一次变了。
    assert_eq!(with(|st| st.saved.reading.clone()), Some(id.clone()));
    let new: Vec<String> = pages()[n..].iter().map(|p| p.ref_.clone()).collect();
    assert_eq!(new, ["shelf".to_string(), addr.clone()]);
    let p = pages().last().cloned().unwrap();
    let (name, _, para, ch, ..) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), para, ch), ("2", 1, 9));
    assert!(p.lines().contains(&format!("{}%", b.pct)));
    assert_eq!(p.handed[1], Node::progress(b.pct as f32 / 100.0).label("第 2 章，共 4 章"));
    let es = entries(&page_at("shelf").unwrap());
    assert_eq!((es[0].title.as_str(), es[0].mark), (TITLE, true));
    assert_eq!(es[0].note, Some(format!("在读 · {}%", b.pct)));
    assert_eq!((es[1].mark, es[1].note.as_deref()), (false, Some("还没读")));

    // 同一屏再报一次：百分比没变，不说。
    let n = pages().len();
    position(&id, "2", (1, 9), (2, 0));
    assert_eq!(pages().len(), n);
    // 这一屏里往下一点，百分比还是那个数：位置存下，不说。
    // 别的章晚到的位置不要。
    position(&id, "1", (0, 5), (1, 0));
    assert_eq!((saved_book(&id).at, saved_book(&id).para), (1, 1));
    // 别的页、没有的书报来的位置不要，不崩。
    event(json!({ "kind": "position", "page": "toc?book=x", "name": "2", "para": 3, "ch": 0, "end_para": 3, "end_ch": 1 }));
    event(json!({ "kind": "position", "page": "reader?book=nobody", "name": "2", "para": 3, "ch": 0, "end_para": 3, "end_ch": 1 }));
    assert_eq!(saved_book(&id).para, 1);

    // 读到这一章的末尾：百分比到 50。
    position(&id, "2", (3, 0), (4, 0));
    assert_eq!(saved_book(&id).pct, 50);

    // 重启：同一个地址交出同一个位置。
    let before = page_at(&addr).unwrap();
    restart();
    let after = page_at(&addr).unwrap();
    assert_eq!(before, after);
    let (name, _, para, ch, ..) = long_text(&after).unwrap();
    assert_eq!((name.as_str(), para, ch), ("2", 3, 0));
    assert_eq!(entries(&page_at("shelf").unwrap())[0].note.as_deref(), Some("在读 · 50%"));

    // 最后一章读到末尾：读完了。
    assert_eq!(chapter(&id, "4")["isError"], false);
    position(&id, "4", (2, 0), (3, 0));
    assert_eq!(entries(&page_at("shelf").unwrap())[0].note.as_deref(), Some("读完了"));
    // 换一本读：那一本标成在读，这一本写读了多少。
    let river = id_of("河边");
    position(&river, "1", (0, 0), (1, 0));
    let es = entries(&page_at("shelf").unwrap());
    assert_eq!((es[0].title.as_str(), es[0].mark, es[0].note.as_deref()), ("河边", true, Some("在读 · 16%")));
    assert_eq!((es[1].mark, es[1].note.as_deref()), (false, Some("读完了")));
}

#[test]
fn chapter_capability_moves_next_prev_and_by_number() {
    let _g = fresh();
    let id = upload_story();
    let addr = reader_addr(&id);
    went();
    // 下一章：位置回到开头。
    assert_eq!(chapter(&id, "next")["isError"], false);
    assert_eq!(went(), vec![addr.clone()]);
    let p = pages().last().cloned().unwrap();
    assert_eq!(p.ref_, addr);
    let (name, paras, para, ch, title, before, after) = long_text(&p).unwrap();
    assert_eq!((name.as_str(), para, ch, title.as_deref()), ("2", 0, 0, Some("第二章 夏天")));
    assert_eq!(paras, story(1));
    assert_eq!(before, Some(Do::call("reader.chapter", json!({ "book": id, "to": "prev" }))));
    assert_eq!(after, Some(Do::call("reader.chapter", json!({ "book": id, "to": "next" }))));
    // 上一章：位置存成「段落数，0」，控件显示最后一屏。
    assert_eq!(chapter(&id, "prev")["isError"], false);
    let b = saved_book(&id);
    assert_eq!((b.at, b.para, b.ch), (0, 4, 0));
    let (name, paras, para, ch, ..) = long_text(&page_at(&addr).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("1", paras.len() as u32, 0));
    // 控件把真的位置报回来，app 照常存。
    position(&id, "1", (2, 30), (4, 0));
    let (_, _, para, ch, ..) = long_text(&page_at(&addr).unwrap()).unwrap();
    assert_eq!((para, ch), (2, 30));
    // 按编号去最后一章：没有往后。再往后是错。编号可以是数。
    assert_eq!(call_cap("reader.chapter", json!({ "book": id, "to": 4 }))["isError"], false);
    let (name, _, para, _, title, before, after) = long_text(&page_at(&addr).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, title.as_deref()), ("4", 0, Some("第四章 冬天")));
    assert!(before.is_some() && after.is_none(), "最后一章没有往后");
    assert_eq!(saved_book(&id).pct, 75);
    assert_eq!(chapter(&id, "next")["isError"], true);
    // 第一章没有往前。
    assert_eq!(chapter(&id, "1")["isError"], false);
    let (name, .., before, after) = long_text(&page_at(&addr).unwrap()).unwrap();
    assert_eq!(name, "1");
    assert!(before.is_none() && after.is_some());
    assert_eq!(chapter(&id, "prev")["isError"], true);
    for bad in ["0", "5", "9999", "", "第一章"] {
        assert_eq!(chapter(&id, bad)["isError"], true, "{bad}");
    }
    assert_eq!(chapter("nobody", "next")["isError"], true);
    assert_eq!(saved_book(&id).at, 0, "做不成的不改位置");
}

#[test]
fn toc_page_lists_every_chapter() {
    let _g = fresh();
    let id = upload_story();
    chapter(&id, "3");
    let addr = format!("toc?book={id}");
    let p = page_at(&addr).unwrap();
    assert_eq!((p.ref_.as_str(), p.title.as_str(), p.parent.as_deref(), p.bare), (addr.as_str(), "目录", Some(reader_addr(&id).as_str()), false));
    // 上面一行：书名，「作者 · 几章」。
    let Node::Col { items, .. } = &p.tree else { panic!("目录是一列") };
    assert_eq!(
        items[0],
        Node::row(vec![Node::text(TITLE).size(Size::Large).bold(), Node::fill(), Node::text("林小满 · 4 章").size(Size::Small).tone(Tone::Soft)])
    );
    let (es, _, unit) = list(&p);
    assert_eq!(unit.as_deref(), Some("章"));
    assert_eq!(es.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), STORY.map(|c| c.0));
    assert!(es[2].mark && es[2].note.as_deref() == Some("在读"));
    assert!(!es[0].mark && es[0].note.is_none());
    assert_eq!(es[0].then, Some(Do::call("reader.chapter", json!({ "book": id, "to": "1" }))));
    assert_eq!(es[3].then, Some(Do::call("reader.chapter", json!({ "book": id, "to": "4" }))));
    assert_eq!(p.spoken, format!("《{TITLE}》的目录，一共 4 章。"));
    // 换了章，目录的页自己说变了。
    chapter(&id, "1");
    let toc = pages().into_iter().rev().find(|p| p.ref_ == addr).unwrap();
    assert!(entries(&toc)[0].mark);

    // 只有一章的书（没有章名的 TXT）也有目录。阅读页没有往前和往后。
    upload("便条.txt", NOTE.as_bytes());
    let note = id_of("便条");
    let p = page_at(&toc_addr(&note)).unwrap();
    assert!(p.lines().contains(&"1 章".to_string()), "{:?}", p.lines());
    let es = entries(&p);
    assert_eq!(es.len(), 1);
    assert!(es[0].mark);
    let (_, paras, .., before, after) = long_text(&page_at(&reader_addr(&note)).unwrap()).unwrap();
    assert_eq!(paras, ["这是一张便条，只有两段话。", "没有章名，也没有目录。"]);
    assert!(before.is_none() && after.is_none());
    // 没有的书：报出错，上一层是书架。
    let p = page_at("toc?book=nobody").unwrap();
    assert!(failed(&p).unwrap().starts_with("没有这本书\n"));
    assert_eq!(p.parent.as_deref(), Some("shelf"));
}

// ───────────────────────── 能力 ─────────────────────────

#[test]
fn capabilities_are_declared_under_the_app_name() {
    let _g = fresh();
    let specs = [ShelfCap.spec(), Open.spec(), ChapterCap.spec(), Delete.spec()];
    assert_eq!(specs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["reader.shelf", "reader.open", "reader.chapter", "reader.delete"]);
    assert!(specs.iter().all(|s| !s.description.is_empty() && s.page.is_none()));
    assert_eq!(specs.map(|s| s.risk), [Risk::Local, Risk::Local, Risk::Local, Risk::Irreversible]);
    assert_eq!(Delete.spec().render_preview(&json!({ "book": "河边" })), "删除《河边》");
    assert_eq!(Open.spec().intents[0].pattern, "读 本地 的 {book:text}");
    // 旧的翻页和排版没有了。
    assert_eq!(call_cap("reader.turn", json!({}))["isError"], Value::Null);
}

#[test]
fn shelf_capability_tells_an_agent_what_is_there() {
    let _g = fresh();
    let empty = ShelfCap.call(json!({})).unwrap();
    assert_eq!(empty.result["books"], json!([]));
    let id = upload_story();
    chapter(&id, "2");
    went();
    let out = ShelfCap.call(json!({})).unwrap();
    assert_eq!(out.result["books"][0], json!({ "id": id, "title": TITLE, "author": "林小满", "chapters": 4, "chapter": "2", "pct": 25, "reading": false }));
    assert!(out.card.unwrap().spoken.contains(TITLE));
    assert!(went().is_empty(), "看书架不换页");
}

#[test]
fn open_capability_finds_a_book_by_part_of_its_title() {
    let _g = fresh();
    assert_eq!(call_cap("reader.open", json!({}))["isError"], true, "书架是空的");
    let id = upload_story();
    upload("《河边》.txt", RIVER.as_bytes());
    let river = id_of("河边");
    went();
    // 书名里的几个字。
    assert_eq!(call_cap("reader.open", json!({ "book": "山里" }))["isError"], false);
    assert_eq!(went(), vec![reader_addr(&id)]);
    assert_eq!(saved_book(&id).when, 0, "只是打开，位置没动");
    // 带着章：章名里的几个字，或者编号。
    assert_eq!(call_cap("reader.open", json!({ "book": "《河边》", "chapter": "结冰" }))["isError"], false);
    assert_eq!(went(), vec![reader_addr(&river)]);
    let (name, .., title, _, _) = long_text(&page_at(&reader_addr(&river)).unwrap()).unwrap();
    assert_eq!((name.as_str(), title.as_deref()), ("3", Some("第三章 结冰")));
    assert_eq!(call_cap("reader.open", json!({ "book": id, "chapter": "2" }))["isError"], false);
    assert_eq!(saved_book(&id).at, 1);
    assert_eq!(call_cap("reader.open", json!({ "book": id, "chapter": "第九章" }))["isError"], true);
    assert_eq!(call_cap("reader.open", json!({ "book": "没有的书" }))["isError"], true);
    // 不写书：在读的那本。
    position(&river, "3", (0, 0), (1, 0));
    went();
    assert_eq!(call_cap("reader.open", json!({}))["isError"], false);
    assert_eq!(went(), vec![reader_addr(&river)]);
}

#[test]
fn delete_capability_removes_the_book_and_its_files() {
    let _g = fresh();
    let id = upload_story();
    upload("《河边》.txt", RIVER.as_bytes());
    let river = id_of("河边");
    position(&id, "1", (1, 0), (2, 0));
    assert_eq!(with(|st| st.saved.reading.clone()), Some(id.clone()));
    went();
    // 没有的书、只对上几个字的书：不删。
    for bad in [json!({ "book": "山里" }), json!({ "book": "nobody" }), json!({})] {
        assert!(Delete.check(&bad).is_err());
        assert_eq!(call_cap("reader.delete", bad)["isError"], true);
    }
    assert_eq!(entries(&page_at("shelf").unwrap()).len(), 2);
    // 人点了阅读页交给系统的那个按钮：先去一页，那一页上才有删除的按钮（点屏的按钮系统不再问）。
    let p = page_at(&reader_addr(&id)).unwrap();
    let Node::Button { label, then: Some(Do::Go { to }), .. } = &p.handed[2] else { panic!("第三个是去页的按钮") };
    assert_eq!(label, "删除这本书");
    let p = page_at(to).unwrap();
    assert_eq!(p.title, "删除这本书");
    let Node::Col { items, .. } = p.tree.clone() else { panic!("一列") };
    let Node::Button { label, then: Some(Do::Call { name, args }), .. } = &items[2] else { panic!("第三个是调能力的按钮") };
    assert_eq!(label, "删除");
    assert_eq!(items[3], Node::link("不删除", reader_addr(&id)));
    assert!(Delete.check(args).is_ok());
    assert_eq!(call_cap(name, args.clone())["isError"], false);
    assert_eq!(went(), vec!["shelf".to_string()]);
    let es = entries(&pages().last().cloned().unwrap());
    assert_eq!(es.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["河边"]);
    assert!(!keys().iter().any(|k| k.starts_with(&id)), "{:?}", keys());
    assert!(with(|st| st.saved.reading.is_none()));
    // 它的两页现在报出错。
    assert!(failed(&page_at(&reader_addr(&id)).unwrap()).unwrap().starts_with("没有这本书\n"));
    assert!(failed(&page_at(&toc_addr(&id)).unwrap()).is_some());
    assert!(failed(&page_at(&remove_addr(&id)).unwrap()).is_some());
    // 重启以后也没有。照完整的书名删另一本。
    restart();
    assert_eq!(entries(&page_at("shelf").unwrap()).len(), 1);
    assert_eq!(call_cap("reader.delete", json!({ "book": "河边" }))["isError"], false);
    assert_eq!(keys(), ["state.json"]);
    assert!(!keys().iter().any(|k| k.starts_with(&river)));
    assert!(list(&page_at("shelf").unwrap()).0.is_empty());
}

// ───────────────────────── 坏的文件、旧的数据 ─────────────────────────

#[test]
fn files_that_cannot_be_read_are_dropped_and_missing_chapters_fail_the_page() {
    let _g = fresh();
    upload("坏的.epub", b"this is not a zip");
    assert_eq!(keys(), ["state.json"]);
    upload("空的.txt", b"  \n\n");
    // 只有图的 EPUB：一个字都没有。
    let container = r#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#;
    let opf = r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let z = zip::make(&[("META-INF/container.xml", container.as_bytes()), ("c.opf", opf.as_bytes()), ("a.xhtml", b"<html><body><img src='x.jpg'/></body></html>")], true);
    upload("画册.epub", &z);
    assert_eq!(keys(), ["state.json"]);
    assert!(with(|st| st.saved.shelf.is_empty() && st.saved.importing.is_none()));
    let p = page_at("shelf").unwrap();
    assert!(p.state.is_normal() && entries(&p).is_empty());
    // 告诉人的卡：一句完整的话。
    let c = card_refused("画册", "里面没有字（可能整本都是图）");
    assert_eq!(c.spoken, "《画册》读不了：里面没有字（可能整本都是图）。传来的文件已经删除。");
    assert_eq!(c.title(), Some("读书"));
    assert!(!c.pin && c.actions.is_empty());
    assert_eq!(card_received("河边", 3).spoken, "《河边》收到了，一共 3 章。它在读书的书架上。");

    // 书架上有这本书，这一章的文件没了：报出错。第一行是短的一句，换行后是说明。
    let id = upload_story();
    host::data_delete(&chapter_key(&id, 0)).unwrap();
    let p = page_at(&reader_addr(&id)).unwrap();
    assert_eq!(failed(&p), Some(format!("这本书打不开\n《{TITLE}》的「第一章 春天」这一章不见了。在控制台里把这本书再传一次。").as_str()));
    assert_eq!((p.title.as_str(), p.parent.as_deref(), p.bare), (TITLE, Some("shelf"), false));
    assert!(p.is_empty());
    // 别的章还在：换过去能读。往前翻到没了的那一章不崩。
    assert_eq!(chapter(&id, "2")["isError"], false);
    assert!(long_text(&page_at(&reader_addr(&id)).unwrap()).is_some());
    assert_eq!(chapter(&id, "prev")["isError"], false);
    assert!(failed(&page_at(&reader_addr(&id)).unwrap()).is_some());
    // 目录没了。
    host::data_write(&toc_key(&id), b"not json").unwrap();
    assert!(failed(&page_at(&reader_addr(&id)).unwrap()).unwrap().contains("目录不见了"));
    assert_eq!(chapter(&id, "next")["isError"], true);
    // 没有的书、没写书。
    for addr in ["reader?book=nobody", "reader"] {
        let p = page_at(addr).unwrap();
        assert!(failed(&p).unwrap().starts_with("没有这本书\n"), "{addr}");
        assert_eq!(p.parent.as_deref(), Some("shelf"));
    }
}

#[test]
fn old_positions_move_to_paragraph_and_character() {
    let _g = fresh();
    let id = upload_story();
    upload("《河边》.txt", RIVER.as_bytes());
    upload("便条.txt", NOTE.as_bytes());
    let (river, note) = (id_of("河边"), id_of("便条"));
    // 旧数据：位置是这一章的第几个字（章名那一段也算），还有一行几个字、一页几行。
    let first = STORY[1].1[0].chars().count();
    let old = json!({
        "shelf": [
            { "id": id, "title": TITLE, "author": "林小满", "chapters": 4, "at": 1, "offset": "第二章 夏天".chars().count() + first + 12 },
            { "id": river, "title": "河边", "chapters": 3, "at": 2, "offset": 99_999 },
            { "id": note, "title": "便条", "chapters": 1, "at": 0, "offset": 0 },
            { "id": "gone", "title": "文件没了的书", "chapters": 9, "at": 30, "offset": 700 }
        ],
        "reading": id, "cols": 17, "rows": 15
    });
    host::data_write("state.json", &serde_json::to_vec(&old).unwrap()).unwrap();
    restart();
    // 字数换成段和字。章名不算正文了，所以段少一。
    let (name, _, para, ch, ..) = long_text(&page_at(&reader_addr(&id)).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("2", 1, 12));
    let es = entries(&page_at("shelf").unwrap());
    let pct = saved_book(&id).pct;
    assert!((30..37).contains(&pct), "{pct}");
    assert_eq!((es[0].mark, es[0].note.clone()), (true, Some(format!("在读 · {pct}%"))));
    // 换不准的（字数比这一章长）落在最后一段的开头。
    let b = saved_book(&river);
    assert_eq!((b.at, b.para, b.ch), (2, 0, 0));
    assert_eq!(es[1].note.as_deref(), Some("读了 66%"));
    // 没读过的还是没读过。
    assert_eq!(es[2].note.as_deref(), Some("还没读"));
    // 文件没了的书：落到最后一章的开头，不崩。它的页报出错。
    let b = saved_book("gone");
    assert_eq!((b.at, b.para, b.ch), (8, 0, 0));
    assert!(failed(&page_at("reader?book=gone").unwrap()).is_some());
    // 换好的存下了：旧的字段不再写。再重启一次，位置不变。
    let text = String::from_utf8(host::data_read("state.json").unwrap()).unwrap();
    assert!(!text.contains("offset") && !text.contains("cols") && !text.contains("rows"), "{text}");
    restart();
    assert_eq!(host::data_read("state.json").map(String::from_utf8).unwrap().unwrap(), text);
    let (_, _, para, ch, ..) = long_text(&page_at(&reader_addr(&id)).unwrap()).unwrap();
    assert_eq!((para, ch), (1, 12));
    assert_eq!(locate(&[], 5), (0, 0));
}

// ───────────────────────── 收书 ─────────────────────────

#[test]
fn a_second_upload_replaces_the_book() {
    let _g = fresh();
    upload("《河边》.txt", &encoding_rs::GB18030.encode(RIVER).0);
    let id = id_of("河边");
    chapter(&id, "2");
    position(&id, "2", (0, 3), (1, 0));
    // 同一个名字再传一次，章数没变：读到哪照旧。
    upload("《河边》.txt", RIVER.replace("涨到了台阶下面", "涨到了门口").as_bytes());
    assert_eq!(with(|st| st.saved.shelf.len()), 1, "还是一本");
    let (name, paras, para, ch, ..) = long_text(&page_at(&reader_addr(&id)).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("2", 0, 3));
    assert_eq!(paras, ["第二年夏天，河水涨到了门口。"]);
    // 章少了：旧的多出来的那章删掉，从头读。
    upload("《河边》.txt", "第一章 搬家\n新的第一段。\n第二章 涨水\n新的第二段。\n".as_bytes());
    assert!(!keys().contains(&format!("{id}-0002")), "{:?}", keys());
    let (name, paras, para, ch, ..) = long_text(&page_at(&reader_addr(&id)).unwrap()).unwrap();
    assert_eq!((name.as_str(), para, ch), ("1", 0, 0));
    assert_eq!(paras, ["新的第一段。"]);
    assert_eq!(entries(&page_at(&toc_addr(&id)).unwrap()).len(), 2);
}

#[test]
fn a_file_that_killed_the_app_twice_is_not_tried_again() {
    let _g = fresh();
    host::data_write("in-太大.epub", &sample_epub(true)).unwrap();
    // 上两次收到这个文件时 app 死了：状态里记着试过两次。
    let saved = Saved { importing: Some(("in-太大.epub".into(), 2)), ..Default::default() };
    host::data_write("state.json", &serde_json::to_vec(&saved).unwrap()).unwrap();
    restart();
    assert_eq!(keys(), ["state.json"]);
    assert!(entries(&page_at("shelf").unwrap()).is_empty());

    // 只死过一次的（比如正好断电）：再试一次，收得下来。
    host::data_write("in-山里.epub", &sample_epub(false)).unwrap();
    let saved = Saved { importing: Some(("in-山里.epub".into(), 1)), ..Default::default() };
    host::data_write("state.json", &serde_json::to_vec(&saved).unwrap()).unwrap();
    restart();
    assert_eq!(entries(&page_at("shelf").unwrap())[0].title, TITLE);
}

#[test]
fn several_files_are_taken_one_after_another() {
    let _g = fresh();
    host::data_write("in-b.txt", "第一章\n乙。\n".as_bytes()).unwrap();
    host::data_write("in-a.txt", "第一章\n甲。\n".as_bytes()).unwrap();
    host::data_write("in-c.epub", &sample_epub(true)).unwrap();
    restart();
    assert_eq!(entries(&page_at("shelf").unwrap()).len(), 3);
    assert!(!keys().iter().any(|k| k.starts_with("in-")));
}

#[test]
fn a_long_epub_is_taken_in_steps_and_the_shelf_is_waiting_meanwhile() {
    let _g = fresh();
    upload("《河边》.txt", RIVER.as_bytes());
    // 一百个文件，每个四千来字节：一步收不完。
    let container = r#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#;
    let names: Vec<String> = (0..100).map(|i| format!("s{i}.xhtml")).collect();
    let items: String = names.iter().enumerate().map(|(i, n)| format!("<item id=\"i{i}\" href=\"{n}\"/>")).collect();
    let refs: String = (0..100).map(|i| format!("<itemref idref=\"i{i}\"/>")).collect();
    let opf = format!("<package><metadata><dc:title>长书</dc:title></metadata><manifest>{items}</manifest><spine>{refs}</spine></package>");
    let bodies: Vec<String> = (0..100).map(|i| xhtml(&format!("第 {i} 节的名字"), &["正文正文正文正文正文正文正文正文。".repeat(80).as_str()])).collect();
    let mut files: Vec<(&str, &[u8])> = vec![("META-INF/container.xml", container.as_bytes()), ("c.opf", opf.as_bytes())];
    for (n, b) in names.iter().zip(&bodies) {
        files.push((n, b.as_bytes()));
    }
    let z = zip::make(&files, true);
    send_file("长书.epub", &z);
    // 在收：书架的页的状态是在等，带一句话。已有的书照常在。
    let p = pages().last().cloned().unwrap();
    assert_eq!((p.ref_.as_str(), waiting(&p)), ("shelf", Some("在收《长书》。")));
    assert_eq!(entries(&p).len(), 1);
    let shown = pages().len();
    let mut steps = 0;
    while importing() {
        import_step();
        steps += 1;
        assert!(steps < 100);
        if importing() {
            assert_eq!(pages().len(), shown, "收的中间不重交书架：电子纸刷一次很慢");
        }
    }
    assert!(steps > 1, "分了几步：{steps}");
    let p = page_at("shelf").unwrap();
    assert!(p.state.is_normal());
    assert_eq!(entries(&p)[0].title, "长书");
    // 没有目录的书：一个文件一章，名字用第一行。
    let id = id_of("长书");
    assert_eq!(saved_book(&id).chapters, 100);
    let es = entries(&page_at(&toc_addr(&id)).unwrap());
    assert_eq!((es.len(), es[0].title.as_str()), (100, "第 0 节的名字"));
    let (_, paras, .., title, _, _) = long_text(&page_at(&reader_addr(&id)).unwrap()).unwrap();
    assert_eq!((paras.len(), title.as_deref()), (1, Some("第 0 节的名字")));
}

/// 大的 TXT 分着收：一块一块解码，汉字和行被块切断了也不坏；系统等一次调用最多等三十秒。
#[test]
fn a_big_gbk_txt_is_taken_in_steps_and_nothing_is_lost() {
    let _g = fresh();
    let mut text = String::from("写在前面的话。\n");
    for c in 1..=60 {
        text.push_str(&format!("第{c}章 第{c}个名字\n"));
        for p in 0..120 {
            text.push_str(&format!("　　第{c}章的第{p}段，凑够长度好让一块放不下：一二三四五六七八九十。\n"));
        }
    }
    let gbk = encoding_rs::GB18030.encode(&text).0.into_owned();
    assert!(gbk.len() > 2 * STEP_BYTES, "{} 字节", gbk.len());
    // 每一种块的大小切出来的章都一样：不管汉字、行在哪被切断。
    let whole = txt::chapters(&gbk);
    assert_eq!(whole.len(), 61);
    assert_eq!(whole[0], ("开头".to_string(), vec!["写在前面的话。".to_string()]));
    assert_eq!(whole[60].0, "第60章 第60个名字");
    for max in [1, 7, 4096, 99_991] {
        let mut feed = txt::Feed::new(&gbk);
        let mut out = Vec::new();
        while !feed.step(&gbk, max, &mut out) {}
        assert!(out == whole, "一块 {max} 字节时不一样");
        if max == 1 {
            break; // 一个字节一块太慢，只验上面这一种就够
        }
    }
    send_file("大书.txt", &gbk);
    assert_eq!(waiting(&page_at("shelf").unwrap()), Some("在收《大书》。"));
    let mut steps = 0;
    while importing() {
        import_step();
        steps += 1;
        assert!(steps < 100);
    }
    assert!(steps > 2, "分了几步：{steps}");
    assert_eq!(saved_book(&id_of("大书")).chapters, 61);
}

// ───────────────────────── 看一眼 ─────────────────────────

/// 把每一页存一份 JSON，给系统画成图看。
/// `READER_DUMP=目录 cargo test -p reader dump_pages_for_layout_check`。没给目录就什么都不做。
#[test]
fn dump_pages_for_layout_check() {
    let Ok(dir) = std::env::var("READER_DUMP") else { return };
    let _g = fresh();
    std::fs::create_dir_all(&dir).unwrap();
    let dump = |name: &str, mut page: Page| {
        page.from = "reader".into();
        std::fs::write(format!("{dir}/{name}.json"), serde_json::to_vec_pretty(&json!({ "page": page })).unwrap()).unwrap();
    };
    dump("reader-shelf-empty", page_at("shelf").unwrap());
    upload("《河边》.txt", RIVER.as_bytes());
    upload("便条.txt", NOTE.as_bytes());
    let id = upload_story();
    // 便条读完了；样书读到第二章的中间，是在读的那本；《河边》还没读。
    let note = id_of("便条");
    position(&note, "1", (0, 0), (2, 0));
    chapter(&id, "2");
    position(&id, "2", (0, 0), (2, 0));
    dump("reader-shelf", page_at("shelf").unwrap());
    dump("reader-reader", page_at(&reader_addr(&id)).unwrap());
    dump("reader-toc", page_at(&toc_addr(&id)).unwrap());
}

/// 看一本真书拆出来是什么样：`READER_SAMPLE=<文件> cargo test -p reader probe_a_real_file -- --nocapture`。没给文件就什么都不做。
#[test]
fn probe_a_real_file() {
    let Ok(path) = std::env::var("READER_SAMPLE") else { return };
    let _g = fresh();
    let bytes = std::fs::read(&path).expect("读得到这个文件");
    let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().into_owned();
    let t0 = std::time::Instant::now();
    upload(&name, &bytes);
    eprintln!("{}（{} 字节）用了 {:?}", name, bytes.len(), t0.elapsed());
    with(|st| {
        let Some(b) = st.saved.shelf.first().cloned() else {
            eprintln!("没收下来。为什么写在上面的日志里。");
            return;
        };
        eprintln!("《{}》 作者：{} 一共 {} 章", b.title, b.author, b.chapters);
        let toc = toc_of(&b.id).unwrap_or_default();
        for (i, t) in toc.iter().enumerate().take(40) {
            let n = host::data_read(&chapter_key(&b.id, i)).map(|x| String::from_utf8_lossy(&x).chars().count()).unwrap_or(0);
            eprintln!("  {:3}  {n:6} 字  {t}", i + 1);
        }
        if let Some(x) = host::data_read(&chapter_key(&b.id, toc.len().min(2).saturating_sub(1))) {
            eprintln!("--- 开头几段 ---\n{}", String::from_utf8_lossy(&x).lines().take(5).collect::<Vec<_>>().join("\n"));
        }
    });
}

// ───────────────────────── 解文件 ─────────────────────────

#[test]
fn epub_gives_title_author_and_sections_in_order() {
    let bytes = sample_epub(true);
    let book = epub::Epub::open(&bytes).unwrap();
    assert_eq!(book.title, TITLE);
    assert_eq!(book.author, "林小满");
    assert_eq!(book.len(), 6);
    assert!(book.has_toc() && !book.locked());
    assert_eq!(book.section(0).unwrap(), (String::new(), vec![]), "封面只有图，没有字");
    let (name, paras) = book.section(1).unwrap();
    assert_eq!(name, "第一章 春天");
    assert_eq!(paras[0], "第一章 春天");
    assert_eq!(paras[1], STORY[0].1[0]);
    assert!(!paras.iter().any(|p| p.contains("不是正文") || p.contains("color")), "head 和 style 里的不要");
    assert_eq!(book.section(2).unwrap().0, "", "目录里没有的文件没有名字");
    let (name, paras) = book.section(3).unwrap();
    assert_eq!(name, "第二章 夏天", "文件名里的 %XX 和空格对得上");
    assert_eq!(paras[3], "R&D 部门的旧同事来住了三天，走的时候说还想再来。");
}

#[test]
fn zip_reads_stored_and_deflated() {
    for deflate in [false, true] {
        let z = zip::make(&[("a.txt", b"hello hello hello hello"), ("目录/b.txt", "中文".as_bytes())], deflate);
        let zip = zip::Zip::open(&z).unwrap();
        assert_eq!(zip.read("a.txt").unwrap(), b"hello hello hello hello");
        assert_eq!(zip.read("目录/b.txt").unwrap(), "中文".as_bytes());
        assert_eq!(zip.read("A.TXT").unwrap(), b"hello hello hello hello", "名字差一个大小写也找得到");
        assert!(zip.read("没有.txt").is_err());
    }
    assert!(zip::Zip::open(b"this is not a zip file at all").is_err());
    assert!(zip::Zip::open(b"").is_err());
    // 截断的文件：目录在最后，没了就不认。
    let z = zip::make(&[("a.txt", b"hello")], true);
    assert!(zip::Zip::open(&z[..z.len() - 10]).is_err());
}

#[test]
fn txt_is_decoded_and_split_by_headings() {
    let text = "书名页的一句话\r\n\r\n第一章 开始\r\n　　第一段。\r\n　　第二段 <不是标签> 照样留着。\r\n第二章 后来\r\n第三段。\r\n";
    let (gbk, _, _) = encoding_rs::GB18030.encode(text);
    assert!(std::str::from_utf8(&gbk).is_err(), "这一份真的不是 UTF‑8");
    let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let bom8: Vec<u8> = [0xef, 0xbb, 0xbf].into_iter().chain(text.bytes()).collect();
    for bytes in [text.as_bytes().to_vec(), gbk.to_vec(), utf16, bom8] {
        let ch = txt::chapters(&bytes);
        let titles: Vec<&str> = ch.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(titles, ["开头", "第一章 开始", "第二章 后来"]);
        assert_eq!(ch[0].1, ["书名页的一句话"]);
        assert_eq!(ch[1].1, ["第一段。", "第二段 <不是标签> 照样留着。"]);
        assert_eq!(ch[2].1, ["第三段。"]);
    }
}

#[test]
fn headings_are_recognized() {
    for yes in ["第一章", "第十二章 风起", "第 3 回 桃园结义", "　　第一百二十回　结局", "第2卷", "Chapter 12", "CHAPTER IV The End", "楔子", "序章 很久以前", "后记", "第一章风起云涌", "第三章：归来", "第12章、夜"] {
        assert!(txt::is_heading(yes), "{yes}");
    }
    for no in ["", "他是第一个到的。", "第三天，下雨了。", "第一章的内容很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长。", "chapter and verse", "第1章的第0段，凑够长度。", "第二回他没有来。", "第一章讲的是一个很长很长很长很长很长很长的故事", "后记里他写道，这本书写了十年。"] {
        assert!(!txt::is_heading(no), "{no}");
    }
}

#[test]
fn txt_without_headings_is_cut_into_pieces() {
    let text: String = (0..3000).map(|i| format!("这是第 {i} 段，没有章名的一本书。\n")).collect();
    let ch = txt::chapters(text.as_bytes());
    assert!(ch.len() > 2, "按长度切开：{}", ch.len());
    assert_eq!(ch[0].0, "正文（1）");
    assert!(ch.iter().all(|c| c.1.iter().map(|p| p.chars().count()).sum::<usize>() < 14000));
    assert_eq!(ch.iter().map(|c| c.1.len()).sum::<usize>(), 3000, "一段都不丢");
    assert!(txt::chapters("\n \n\u{3000}\n".as_bytes()).is_empty());
}

/// 卷名下面紧跟章名：合成一个。书开头抄的一列目录：每一行下面都没有字，不算章。
#[test]
fn stacked_headings_do_not_pile_up() {
    let text = "第一章 甲\n第二章 乙\n第三章 丙\n\n第一卷 山\n第一章 甲\n正文一。\n第二章 乙\n正文二。\n";
    let ch = txt::chapters(text.as_bytes());
    let titles: Vec<&str> = ch.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(titles, ["第一卷 山 第一章 甲", "第二章 乙"]);
}

// ───────────────────────── MOBI、AZW3 ─────────────────────────

use mobi::make as mk;

fn spec<'a>(version: usize, comp: usize, text: &'a [u8]) -> mk::Spec<'a> {
    mk::Spec { title: "样书", author: "某人", version, comp, locked: false, text, ncx: vec![], frag: vec![], skel: vec![], boundary: None }
}

/// 书架上这本书的每一章：名字和段。
fn chapters_of(title: &str) -> Vec<(String, Vec<String>)> {
    let id = id_of(title);
    toc_of(&id).unwrap().into_iter().enumerate().map(|(i, t)| (t, raw_paras(&id, i).unwrap())).collect()
}

fn at(text: &str, what: &str) -> usize {
    text.find(what).unwrap_or_else(|| panic!("正文里有 {what}"))
}

/// 老的 MOBI，书里自己排了一页目录：章名从那一页的链接来，分页的标记分章。
fn old_mobi_text() -> String {
    let body = "<html><head><guide><reference type=\"toc\" title=\"目录\" filepos=AAAAAAAAAA /></guide></head><body>\
        <p>封面上的字</p><mbp:pagebreak/>\
        <p>目录</p><p><a filepos=BBBBBBBBBB>第一回 起</a></p><p><a filepos=CCCCCCCCCC>第二回 承</a></p><mbp:pagebreak/>\
        <h2>第一回 起</h2><p>甲说了一句。</p><p>乙答了一句。</p><mbp:pagebreak/>\
        <p>这一页在目录里没名字。</p><mbp:pagebreak/>\
        <h2>第二回 承</h2><p>丙走了。</p></body></html>";
    let fill = |s: String, mark: &str, what: &str| s.replace(mark, &format!("{:010}", at(&s, what)));
    let s = fill(body.to_string(), "AAAAAAAAAA", "<p>目录</p>");
    let s = fill(s, "BBBBBBBBBB", "<h2>第一回");
    fill(s, "CCCCCCCCCC", "<h2>第二回")
}

#[test]
fn an_old_mobi_takes_chapter_names_from_its_own_contents_page() {
    for comp in [1, 2, 0x4448] {
        let _g = fresh();
        let text = old_mobi_text();
        upload("样书.mobi", &mk::pdb(&mk::book(spec(6, comp, text.as_bytes()))));
        let b = saved_book(&id_of("样书"));
        assert_eq!(b.author, "某人");
        let ch = chapters_of("样书");
        let names: Vec<&str> = ch.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["封面上的字", "第一回 起", "第二回 承"], "压缩方式 {comp}：目录页自己不是一章的名字，它接在封面后面");
        assert_eq!(ch[1].1, ["第一回 起", "甲说了一句。", "乙答了一句。", "这一页在目录里没名字。"], "没名字的页接在上一章后面");
        assert_eq!(ch[2].1, ["第二回 承", "丙走了。"]);
        assert!(keys().iter().all(|k| !k.starts_with("in-")), "原文件删了");
    }
}

#[test]
fn an_old_mobi_with_an_index_is_cut_where_the_index_points() {
    let _g = fresh();
    // 没有分页的标记，章在哪全看索引表。
    let text = "<html><body><p>书前面的话。</p><h1>上</h1><p>一二三。</p><h1>下</h1><p>四五六。</p></body></html>";
    let (strings, offs) = mk::strings(&["上 &#31687;", "下篇"]);
    let rows = vec![("00".to_string(), vec![vec![at(text, "<h1>上")], vec![1], vec![offs[0]], vec![0]]), ("01".to_string(), vec![vec![at(text, "<h1>下")], vec![1], vec![offs[1]], vec![0]])];
    let mut s = spec(6, 2, text.as_bytes());
    s.ncx = mk::index(&[(1, 1), (2, 1), (3, 1), (4, 1)], &rows, Some(strings));
    upload("样书.prc", &mk::pdb(&mk::book(s)));
    let ch = chapters_of("样书");
    assert_eq!(ch.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["书前面的话。", "上 篇", "下篇"], "名字里的 &#…; 换成字");
    assert_eq!(ch[1].1, ["上", "一二三。"]);
    assert_eq!(ch[2].1, ["下", "四五六。"]);
}

/// AZW3：两个文件。第一个文件的骨架里插两块，两章都在这个文件里；第二个文件一块。
fn azw3(comp: usize, version_first: Option<Vec<Vec<u8>>>) -> Vec<u8> {
    let skel = |n: usize| format!("<html><head><title>文件{n}</title></head><body></body></html>");
    let frags = ["<h1>第一章</h1><p>天亮了。</p>", "<p>雨停了。</p><h1 id=\"c2\">第二章</h1><p>风起了。</p>", "<h1>第三章</h1><p>人散了。</p>"];
    let (s0, s1) = (skel(0), skel(1));
    let hole = |s: &str| s.find("</body>").unwrap();
    // 正文：骨架 0、它的两块、骨架 1、它的一块。
    let text = format!("{s0}{}{}{s1}{}", frags[0], frags[1], frags[2]);
    let p1 = s0.len() + frags[0].len() + frags[1].len();
    // 每一块插在整本的哪里。第二块接在第一块后面。
    let ins = [hole(&s0), hole(&s0) + frags[0].len(), p1 + hole(&s1)];
    let frag_rows: Vec<(String, Vec<Vec<usize>>)> = (0..3).map(|i| (format!("{:010}", ins[i]), vec![vec![0], vec![i / 2], vec![i], vec![0, frags[i].len()]])).collect();
    let skel_rows = vec![("SKEL0000000000".to_string(), vec![vec![2], vec![0, s0.len()]]), ("SKEL0000000001".to_string(), vec![vec![1], vec![p1, s1.len()]])];
    let (strings, offs) = mk::strings(&["第一章 晨", "第二章 风", "第三章 散"]);
    // 目录：第二章指到第二块的中间。
    let mid = frags[1].find("<h1").unwrap();
    let ncx_rows: Vec<(String, Vec<Vec<usize>>)> = [(0, 0), (1, mid), (2, 0)].iter().enumerate().map(|(i, (row, off))| (format!("{i:02}"), vec![vec![0], vec![1], vec![offs[i]], vec![0], vec![*row, *off]])).collect();
    let mut s = spec(8, comp, text.as_bytes());
    s.title = "新样书";
    s.ncx = mk::index(&[(1, 1), (2, 1), (3, 1), (4, 1), (6, 2)], &ncx_rows, Some(strings));
    s.frag = mk::index(&[(2, 1), (3, 1), (4, 1), (6, 2)], &frag_rows, None);
    s.skel = mk::index(&[(1, 1), (6, 2)], &skel_rows, None);
    let new = mk::book(s);
    match version_first {
        None => mk::pdb(&new),
        Some(mut recs) => {
            recs.push(b"BOUNDARY".to_vec());
            recs.extend(new);
            mk::pdb(&recs)
        }
    }
}

#[test]
fn an_azw3_is_put_together_from_skeletons_and_fragments() {
    for comp in [2, 0x4448] {
        let _g = fresh();
        upload("新样书.azw3", &azw3(comp, None));
        let ch = chapters_of("新样书");
        assert_eq!(ch.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["第一章 晨", "第二章 风", "第三章 散"]);
        assert_eq!(ch[0].1, ["第一章", "天亮了。", "雨停了。"], "压缩方式 {comp}：第二章从目录指的地方起，前面的还是第一章的");
        assert_eq!(ch[1].1, ["第二章", "风起了。"]);
        assert_eq!(ch[2].1, ["第三章", "人散了。"], "骨架里 <title> 的字不是正文");
    }
}

#[test]
fn a_mobi_holding_both_kinds_is_read_as_the_new_one() {
    let _g = fresh();
    let text = old_mobi_text();
    let mut old = spec(6, 2, text.as_bytes());
    let n = mk::book(spec(6, 2, text.as_bytes())).len();
    old.boundary = Some(n + 1);
    let bytes = azw3(2, Some(mk::book(old)));
    upload("合订.mobi", &bytes);
    assert_eq!(chapters_of("新样书").len(), 3, "读的是后半的那一份");
    // 让它读前半（只有测试能这么做）：老的那份也是好的。
    let mut feed = mobi::Feed::pick(&bytes, true).unwrap();
    let mut out = Vec::new();
    while !feed.step(&bytes, 1 << 20, &mut out).unwrap() {}
    assert_eq!(out.iter().filter(|s| !s.name.is_empty()).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["第一回 起", "第二回 承"]);
}

#[test]
fn a_locked_mobi_is_refused_with_a_reason() {
    let _g = fresh();
    let mut s = spec(8, 2, b"<p>x</p>");
    s.locked = true;
    upload("买来的.azw", &mk::pdb(&mk::book(s)));
    with(|st| assert!(st.saved.shelf.is_empty()));
    assert!(keys().iter().all(|k| !k.starts_with("in-")), "收不了的文件删掉");
    upload("乱写的.mobi", b"not a book at all, but long enough to have a header: 0123456789012345678901234567890123456789");
    with(|st| assert!(st.saved.shelf.is_empty()));
}

#[test]
fn a_mobi_with_no_contents_and_no_breaks_is_cut_by_heading_lines_in_steps() {
    let _g = fresh();
    // 个人文档转出来的常是这样：一整块，没有目录。大到要分好几步。
    let mut text = String::from("<html><body><p>写在前面。</p>");
    for c in 1..=40 {
        text.push_str(&format!("<p>第{c}章 路</p>"));
        for i in 0..200 {
            text.push_str(&format!("<p>这是第{c}章的第{i}段，写得长一点好凑够字数，再长一点，再长一点。</p>"));
        }
    }
    text.push_str("</body></html>");
    assert!(text.len() > 3 * STEP_BYTES);
    send_file("长样书.mobi", &mk::pdb(&mk::book(spec(6, 2, text.as_bytes()))));
    let mut steps = 0;
    while importing() {
        import_step();
        steps += 1;
    }
    assert!(steps > 4, "分了好几步：{steps}");
    let ch = chapters_of("样书");
    assert_eq!(ch.len(), 41);
    assert_eq!(ch[0], ("开头".to_string(), vec!["写在前面。".to_string()]));
    assert_eq!(ch[40].0, "第40章 路");
    assert_eq!(ch[40].1.len(), 200);
    assert_eq!(ch[40].1[199], "这是第40章的第199段，写得长一点好凑够字数，再长一点，再长一点。");
}
