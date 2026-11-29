//! 整条路的测试：做一本假的书放进数据目录，照控制台传来的样子通知 app。

use super::*;
use std::sync::{Mutex as StdMutex, MutexGuard};

static SERIAL: StdMutex<()> = StdMutex::new(());

/// 测试共用一份全局状态，所以一个一个跑，每个从干净的开始。
fn fresh() -> MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    host::test::reset();
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    g
}

/// 像重启了一样：内存里的状态丢掉，数据目录留着。
fn restart() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    first_page();
    settle();
}

fn page_text() -> String {
    host::test::pages().last().expect("交过页").lines().join("\n")
}

fn act(key: &str) {
    on_event(&json!({ "kind": "action", "key": key, "card": PAGE }));
}

fn tap_item(k: &str) {
    on_event(&json!({ "kind": "action", "key": "item", "item": k, "card": PAGE }));
}

/// 收书是一步一步在定时器里做的：测试里让它一直到点，直到收完。
fn settle() {
    for _ in 0..10_000 {
        if with(|st| st.job.is_none()) {
            return;
        }
        on_event(&json!({ "kind": "timer", "tag": "import" }));
    }
    panic!("收书一直没收完");
}

/// 照控制台的样子传一个文件：放进数据目录叫 in-<名字>，再发 file 事件。
fn upload(name: &str, bytes: &[u8]) {
    let key = format!("in-{name}");
    host::data_write(&key, bytes).unwrap();
    on_event(&json!({ "kind": "file", "name": key, "size": bytes.len() }));
    settle();
}

fn xhtml(title: &str, paras: &[&str]) -> String {
    let body: String = paras.iter().map(|p| format!("<p>{p}</p>")).collect();
    format!("<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>不是正文</title><style>p{{color:red}}</style></head><body><h1>{title}</h1>{body}</body></html>")
}

/// 一本小书：封面只有图；第一章分在两个文件里（目录里只有前一个）；第二章的文件名带空格和中文。
fn sample_epub(deflate: bool) -> Vec<u8> {
    let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>三体 &amp; 黑暗森林</dc:title>
    <dc:creator opf:role="aut">刘慈欣</dc:creator>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="cover" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1b" href="text/ch1b.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/%E7%AC%AC%E4%BA%8C%E7%AB%A0%20b.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="cover"/><itemref idref="c1"/><itemref idref="c1b"/><itemref idref="c2"/>
  </spine>
</package>"#;
    let ncx = r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>
<navPoint id="n1" playOrder="1"><navLabel><text>第一章 科学边界</text></navLabel><content src="text/ch1.xhtml#top"/></navPoint>
<navPoint id="n2" playOrder="2"><navLabel><text>第二章 台球</text></navLabel><content src="text/%E7%AC%AC%E4%BA%8C%E7%AB%A0%20b.xhtml"/></navPoint>
</navMap></ncx>"#;
    let cover = r#"<html><body><img src="cover.jpg"/></body></html>"#;
    let long = "汪淼觉得，来找他的这四个人是一个奇怪的组合。".repeat(40);
    let ch1 = xhtml("第一章 科学边界", &["第一段：两名警察和两名军人。", &long]);
    let ch1b = xhtml("", &["这一段在第二个文件里，还是第一章。"]);
    let ch2 = xhtml("第二章 台球", &["丁仪的住所是一套崭新的三居室。", "R&amp;D 的人也来了。"]);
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
        ],
        deflate,
    )
}

fn keys() -> Vec<String> {
    // timers.qapp.json 是 qapp 自己记定时器的，不算这个 app 的文件。
    let mut k: Vec<String> = host::data_list().into_iter().filter(|k| k != "timers.qapp.json").collect();
    k.sort();
    k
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
fn epub_gives_title_author_and_sections_in_order() {
    let bytes = sample_epub(true);
    let book = epub::Epub::open(&bytes).unwrap();
    assert_eq!(book.title, "三体 & 黑暗森林");
    assert_eq!(book.author, "刘慈欣");
    assert_eq!(book.len(), 4);
    assert!(book.has_toc() && !book.locked());
    assert_eq!(book.section(0).unwrap(), (String::new(), vec![]), "封面只有图，没有字");
    let (name, paras) = book.section(1).unwrap();
    assert_eq!(name, "第一章 科学边界");
    assert_eq!(paras[0], "第一章 科学边界");
    assert_eq!(paras[1], "第一段：两名警察和两名军人。");
    assert!(!paras.iter().any(|p| p.contains("不是正文") || p.contains("color")), "head 和 style 里的不要");
    assert_eq!(book.section(2).unwrap().0, "", "目录里没有的文件没有名字");
    let (name, paras) = book.section(3).unwrap();
    assert_eq!(name, "第二章 台球", "文件名里的 %XX 和空格对得上");
    assert_eq!(paras.last().unwrap(), "R&D 的人也来了。");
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

#[test]
fn an_uploaded_epub_lands_on_the_shelf_and_reads_through() {
    let _g = fresh();
    first_page();
    assert!(page_text().contains("书架是空的"));
    assert!(page_text().contains("传文件"), "空书架上要说书怎么来：{}", page_text());

    upload("三体.epub", &sample_epub(true));
    let t = page_text();
    assert!(t.contains("收到《三体 & 黑暗森林》，2 章"), "{t}");
    assert!(t.contains("刘慈欣"), "{t}");
    assert!(!keys().iter().any(|k| k.starts_with("in-")), "收完了原文件删掉：{:?}", keys());
    let id = with(|st| st.saved.shelf[0].id.clone());
    assert_eq!(keys(), [format!("{id}-0000"), format!("{id}-0001"), format!("{id}-toc"), "state.json".to_string()]);

    tap_item(&format!("book:{id}"));
    let t = page_text();
    assert!(t.contains("第一章 科学边界") && t.contains("第一段：两名警察和两名军人。"), "{t}");
    assert!(t.contains("第 1 章，共 2 章"), "{t}");
    // 一直往后翻：经过第一章的第二个文件，到第二章，到头。
    let mut seen = String::new();
    for _ in 0..50 {
        seen.push_str(&page_text());
        let before = with(|st| (current(st).unwrap().at, current(st).unwrap().offset));
        act("next");
        if with(|st| (current(st).unwrap().at, current(st).unwrap().offset)) == before {
            break;
        }
    }
    assert!(seen.contains("这一段在第二个文件里，还是第一章。"), "目录里没名字的文件接在上一章后面");
    assert!(seen.contains("丁仪的住所") && seen.contains("R&D 的人也来了。"));
    assert!(page_text().contains("第 2 章，共 2 章"));
    assert!(!page_text().contains("下一页"), "最后一页没有下一页：{}", page_text());
    // 往回翻一页，记住位置；重启以后还在这里。
    act("prev");
    let here = page_text();
    restart();
    assert_eq!(page_text(), here, "重启以后接着读");
    // 目录：点第一章回到开头。
    act("toc");
    assert!(page_text().contains("第一章 科学边界") && page_text().contains("第二章 台球"));
    tap_item("ch:0");
    assert!(page_text().contains("第一段：两名警察和两名军人。"));
}

#[test]
fn a_txt_in_gbk_reads_and_a_second_upload_replaces_it() {
    let _g = fresh();
    first_page();
    let text = "第一章 起\n第一段。\n第二章 承\n第二段。\n第三章 转\n第三段。\n";
    upload("《围城》.txt", &encoding_rs::GB18030.encode(text).0);
    assert!(page_text().contains("收到《围城》，3 章"), "{}", page_text());
    let id = with(|st| st.saved.shelf[0].id.clone());
    tap_item(&format!("book:{id}"));
    act("next");
    assert!(page_text().contains("第二段。"), "{}", page_text());
    // 同一个名字再传一次，章少了：旧的多出来的那章删掉，从头读。
    act("shelf");
    upload("《围城》.txt", "第一章 起\n新的第一段。\n第二章 承\n新的第二段。\n".as_bytes());
    assert_eq!(with(|st| st.saved.shelf.len()), 1, "还是一本");
    assert!(!keys().contains(&format!("{id}-0002")), "{:?}", keys());
    tap_item(&format!("book:{id}"));
    assert!(page_text().contains("新的第一段。"), "{}", page_text());
}

#[test]
fn deleting_a_book_removes_its_files() {
    let _g = fresh();
    first_page();
    upload("a.txt", "第一章\n甲书。\n".as_bytes());
    upload("b.txt", "第一章\n乙书。\n".as_bytes());
    assert_eq!(with(|st| st.saved.shelf.iter().map(|b| b.title.clone()).collect::<Vec<_>>()), ["b", "a"], "后收的在前");
    let id = with(|st| st.saved.shelf[1].id.clone());
    tap_item(&format!("book:{id}"));
    act("remove");
    assert!(page_text().contains("删掉《a》？"));
    act("back");
    assert!(page_text().contains("甲书。"), "点了不删就回去接着读");
    act("remove");
    act("remove_yes");
    assert!(page_text().contains("《a》删掉了") && !page_text().contains("甲书"));
    assert!(!keys().iter().any(|k| k.starts_with(&id)), "{:?}", keys());
    assert_eq!(with(|st| st.saved.shelf.len()), 1);
    restart();
    assert!(page_text().contains("书架"), "在读的书删了，重启回书架");
}

#[test]
fn files_that_cannot_be_read_are_dropped_with_a_note() {
    let _g = fresh();
    first_page();
    upload("坏的.epub", b"this is not a zip");
    let t = page_text();
    assert!(t.contains("《坏的》读不了") && t.contains("已经删掉了"), "{t}");
    assert_eq!(keys(), ["state.json"]);

    upload("空的.txt", b"  \n\n");
    assert!(page_text().contains("《空的》读不了：里面没有字"), "{}", page_text());

    // 只有图的 EPUB：一个字都没有。
    let container = r#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#;
    let opf = r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let z = zip::make(&[("META-INF/container.xml", container.as_bytes()), ("c.opf", opf.as_bytes()), ("a.xhtml", b"<html><body><img src='x.jpg'/></body></html>")], true);
    upload("画册.epub", &z);
    assert!(page_text().contains("《画册》读不了：里面没有字"), "{}", page_text());
    assert_eq!(keys(), ["state.json"]);
    assert!(with(|st| st.saved.shelf.is_empty() && st.saved.importing.is_none()));
}

#[test]
fn a_file_that_killed_the_app_twice_is_not_tried_again() {
    let _g = fresh();
    host::data_write("in-太大.epub", &sample_epub(true)).unwrap();
    // 上两次收到这个文件时 app 死了：状态里记着试过两次。
    let saved = Saved { importing: Some(("in-太大.epub".into(), 2)), ..Default::default() };
    host::data_write("state.json", &serde_json::to_vec(&saved).unwrap()).unwrap();
    first_page();
    settle();
    assert!(page_text().contains("《太大》读不了"), "{}", page_text());
    assert_eq!(keys(), ["state.json"]);

    // 只死过一次的（比如正好断电）：再试一次，收得下来。
    host::data_write("in-三体.epub", &sample_epub(false)).unwrap();
    let saved = Saved { importing: Some(("in-三体.epub".into(), 1)), ..Default::default() };
    host::data_write("state.json", &serde_json::to_vec(&saved).unwrap()).unwrap();
    restart();
    assert!(page_text().contains("收到《三体 & 黑暗森林》"), "{}", page_text());
}

#[test]
fn several_files_are_taken_one_after_another() {
    let _g = fresh();
    host::data_write("in-b.txt", "第一章\n乙。\n".as_bytes()).unwrap();
    host::data_write("in-a.txt", "第一章\n甲。\n".as_bytes()).unwrap();
    host::data_write("in-c.epub", &sample_epub(true)).unwrap();
    first_page();
    settle();
    assert_eq!(with(|st| st.saved.shelf.len()), 3);
    assert!(!keys().iter().any(|k| k.starts_with("in-")));
}

#[test]
fn a_long_epub_is_taken_in_steps_and_the_shelf_shows_progress() {
    let _g = fresh();
    first_page();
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
    host::data_write("in-长书.epub", &z).unwrap();
    on_event(&json!({ "kind": "file", "name": "in-长书.epub", "size": z.len() }));
    assert!(page_text().contains("在收《长书》"), "{}", page_text());
    let mut steps = 0;
    while with(|st| st.job.is_some()) {
        on_event(&json!({ "kind": "timer", "tag": "import" }));
        steps += 1;
        assert!(steps < 100);
    }
    assert!(steps > 1, "分了几步：{steps}");
    assert!(page_text().contains("收到《长书》，100 章"), "{}", page_text());
    // 没有目录的书：一个文件一章，名字用第一行。
    assert_eq!(with(|st| st.saved.shelf[0].chapters), 100);
    let id = with(|st| st.saved.shelf[0].id.clone());
    tap_item(&format!("book:{id}"));
    act("toc");
    assert!(page_text().contains("第 0 节的名字"), "{}", page_text());
}

/// 看一本真书拆出来是什么样：`READER_SAMPLE=<文件> cargo test -p reader probe_a_real_file -- --nocapture`。没给文件就什么都不做。
#[test]
fn probe_a_real_file() {
    let Ok(path) = std::env::var("READER_SAMPLE") else { return };
    let _g = fresh();
    let bytes = std::fs::read(&path).expect("读得到这个文件");
    let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().into_owned();
    first_page();
    let t0 = std::time::Instant::now();
    upload(&name, &bytes);
    eprintln!("{}（{} 字节）用了 {:?}", name, bytes.len(), t0.elapsed());
    eprintln!("{}", page_text());
    with(|st| {
        let Some(b) = st.saved.shelf.first().cloned() else { return };
        eprintln!("《{}》 作者：{} 一共 {} 章", b.title, b.author, b.chapters);
        let toc: Vec<String> = host::data_read(&toc_key(&b.id)).and_then(|x| serde_json::from_slice(&x).ok()).unwrap_or_default();
        for (i, t) in toc.iter().enumerate().take(40) {
            let n = host::data_read(&chapter_key(&b.id, i)).map(|x| String::from_utf8_lossy(&x).chars().count()).unwrap_or(0);
            eprintln!("  {i:3}  {n:6} 字  {t}");
        }
        if let Some(x) = host::data_read(&chapter_key(&b.id, toc.len().min(2).saturating_sub(1))) {
            eprintln!("--- 开头几段 ---\n{}", String::from_utf8_lossy(&x).lines().take(5).collect::<Vec<_>>().join("\n"));
        }
    });
}

/// 大的 TXT 分着收：一块一块解码，汉字和行被块切断了也不坏；系统等一次调用最多等三十秒。
#[test]
fn a_big_gbk_txt_is_taken_in_steps_and_nothing_is_lost() {
    let _g = fresh();
    first_page();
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
    host::data_write("in-大书.txt", &gbk).unwrap();
    on_event(&json!({ "kind": "file", "name": "in-大书.txt", "size": gbk.len() }));
    assert!(page_text().contains("在收《大书》"), "{}", page_text());
    let mut steps = 0;
    while with(|st| st.job.is_some()) {
        on_event(&json!({ "kind": "timer", "tag": "import" }));
        steps += 1;
        assert!(steps < 100);
    }
    assert!(steps > 2, "分了几步：{steps}");
    assert!(page_text().contains("收到《大书》，61 章"), "{}", page_text());
}

/// 卷名下面紧跟章名：合成一个。书开头抄的一列目录：每一行下面都没有字，不算章。
#[test]
fn stacked_headings_do_not_pile_up() {
    let text = "第一章 甲\n第二章 乙\n第三章 丙\n\n第一卷 山\n第一章 甲\n正文一。\n第二章 乙\n正文二。\n";
    let ch = txt::chapters(text.as_bytes());
    let titles: Vec<&str> = ch.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(titles, ["第一卷 山 第一章 甲", "第二章 乙"]);
}
