//! 读书：读自己传进来的书（EPUB、TXT）。书从控制台传（qingos 的 ADR 0061），不联网。
//!
//! 和微信读书（apps/weread）一样：界面是一页（ref 是 `main`），换内容就整页再交一次；正文一章一个文件，开一章时分页。
//! 不一样的只有书从哪来：传进来的文件叫 `in-<文件名>`，收的时候拆成一章一个文件，原文件删掉。
//!
//! 数据目录里的文件：
//! - `state.json`：书架、每本书读到哪、排版。
//! - `<书的编号>-toc`：这本书每一章的名字（JSON 数组）。
//! - `<书的编号>-<四位数>`：一章的正文，一行一段。

mod epub;
mod txt;
mod zip;

use qapp::prelude::*;
use std::sync::Mutex;

const PAGE: &str = "main";
const SHELF_ROWS: usize = 7;
const TOC_ROWS: usize = 9;
/// 控制台传来的文件的名字都以它开头。
const INBOX: &str = "in-";
/// 收书时一步最多解多少字节的正文。一步太久，屏上点了没反应。
const STEP_BYTES: usize = 200_000;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Book {
    id: String,
    title: String,
    #[serde(default)]
    author: String,
    /// 一共几章。
    #[serde(default)]
    chapters: usize,
    /// 读到第几章（从 0 数）。
    #[serde(default)]
    at: usize,
    /// 这一页第一个字在这章里是第几个字。按字数记，改了一页放几个字也找得回来。
    #[serde(default)]
    offset: usize,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    /// 最近读的、最近收的在前。
    #[serde(default)]
    shelf: Vec<Book>,
    /// 在读哪一本：书的编号。
    #[serde(default)]
    reading: Option<String>,
    /// 一行放几个汉字、一页放几行。屏和字号归系统，app 量不了，所以让人自己调。
    #[serde(default = "default_cols")]
    cols: usize,
    #[serde(default = "default_rows")]
    rows: usize,
    /// 正在收哪个文件、试了几次。收到一半 app 死了（文件太大）的，第二次就不再试。
    #[serde(default)]
    importing: Option<(String, u8)>,
}

fn default_cols() -> usize {
    17
}
fn default_rows() -> usize {
    15
}

impl Default for Saved {
    fn default() -> Self {
        Saved { shelf: vec![], reading: None, cols: default_cols(), rows: default_rows(), importing: None }
    }
}

#[derive(Clone, PartialEq)]
enum View {
    Shelf { page: usize },
    Reader,
    Toc { page: usize },
    Format,
    /// 问一句：真的删这本书吗。
    Remove,
    Error { text: String },
}

/// 正在收的一本书。
struct Job {
    /// 传来的文件在数据目录里的名字（`in-…`）。
    file: String,
    id: String,
    title: String,
    author: String,
    /// EPUB：整个文件，每一步重新打开；下一步从第几个文件解起；一共几个。
    epub: Option<(Vec<u8>, usize, usize)>,
    /// TXT：整个文件，和解到哪了。
    txt: Option<(Vec<u8>, txt::Feed)>,
    /// EPUB 里攒着的一章：名字和段。目录里没名字的文件接在它后面。
    open: Option<(String, Vec<String>)>,
    /// 写好的每一章的名字。
    titles: Vec<String>,
}

struct State {
    saved: Saved,
    view: View,
    /// 在读的这本书每一章的名字。
    toc: Vec<String>,
    /// 现在这一章的段，和分好的页。
    paras: Vec<String>,
    pages: Vec<(usize, Vec<String>)>,
    job: Option<Job>,
    /// 书架上面的一句话：收到了哪本、哪本读不了。
    note: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(|| {
        let saved: Saved = host::data_read("state.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        State { saved, view: View::Shelf { page: 0 }, toc: vec![], paras: vec![], pages: vec![], job: None, note: String::new() }
    });
    f(st)
}

fn save(st: &State) {
    if let Ok(b) = serde_json::to_vec(&st.saved) {
        let _ = host::data_write("state.json", &b);
    }
}

fn chapter_key(id: &str, n: usize) -> String {
    format!("{id}-{n:04}")
}

fn toc_key(id: &str) -> String {
    format!("{id}-toc")
}

fn current(st: &State) -> Option<&Book> {
    let id = st.saved.reading.as_ref()?;
    st.saved.shelf.iter().find(|b| &b.id == id)
}

fn current_mut(st: &mut State) -> Option<&mut Book> {
    let id = st.saved.reading.clone()?;
    st.saved.shelf.iter_mut().find(|b| b.id == id)
}

// ───────────────────────── 收书 ─────────────────────────

/// 文件名变成书的编号：同一个名字再传一次是同一本，盖掉旧的。
fn book_id(name: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in name.as_bytes() {
        h = (h ^ *b as u32).wrapping_mul(0x01000193);
    }
    format!("b{h:08x}")
}

/// 传来的文件叫什么书：去掉前缀和扩展名。
fn stem(file: &str) -> String {
    let name = file.strip_prefix(INBOX).unwrap_or(file);
    let name = name.rsplit_once('.').map(|(a, _)| a).unwrap_or(name);
    name.trim().trim_matches(['《', '》']).to_string()
}

/// 看看有没有传来的文件，有就开始收。一次收一本。
fn scan_inbox(st: &mut State) {
    while st.job.is_none() {
        let Some(file) = host::data_list().into_iter().filter(|k| k.starts_with(INBOX)).min() else {
            return;
        };
        let tries = match &st.saved.importing {
            Some((f, n)) if f == &file => *n,
            _ => 0,
        };
        if tries >= 2 {
            // 前两次收到一半 app 都死了：多半是文件太大，内存放不下。不再试，不然每次起来都死在这里。
            give_up(st, &file, anyhow!("文件太大，或者是坏的"));
            continue;
        }
        st.saved.importing = Some((file.clone(), tries + 1));
        save(st);
        match start(&file) {
            Ok(job) => {
                st.job = Some(job);
                host::after(0, "import");
            }
            Err(e) => give_up(st, &file, e),
        }
    }
}

fn start(file: &str) -> Result<Job> {
    let bytes = host::data_read(file).ok_or_else(|| anyhow!("读不出来"))?;
    let name = file.strip_prefix(INBOX).unwrap_or(file);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let mut job = Job { file: file.to_string(), id: book_id(name), title: stem(file), author: String::new(), epub: None, txt: None, open: None, titles: vec![] };
    match ext.as_str() {
        "epub" => {
            let book = epub::Epub::open(&bytes)?;
            if book.locked() {
                bail!("这本书有出版社加的锁（DRM）");
            }
            if !book.title.trim().is_empty() {
                job.title = book.title.trim().to_string();
            }
            job.author = book.author.trim().to_string();
            let total = book.len();
            job.epub = Some((bytes, 0, total));
        }
        "txt" => {
            let feed = txt::Feed::new(&bytes);
            job.txt = Some((bytes, feed));
        }
        other => bail!("不认识 .{other} 这种文件"),
    }
    Ok(job)
}

/// 写一章，名字记进目录。
fn write_chapter(job: &mut Job, title: String, paras: Vec<String>) -> Result<()> {
    host::data_write(&chapter_key(&job.id, job.titles.len()), paras.join("\n").as_bytes())?;
    job.titles.push(title);
    Ok(())
}

/// 攒着的那一章写下去。太长的切开。
fn flush(job: &mut Job) -> Result<()> {
    if let Some((title, paras)) = job.open.take() {
        let mut pieces = Vec::new();
        txt::split_long(&title, paras, &mut pieces);
        for (t, p) in pieces {
            write_chapter(job, t, p)?;
        }
    }
    Ok(())
}

/// 收书的一步。回 true 是这本收完了。
fn step(job: &mut Job) -> Result<bool> {
    if let Some((bytes, mut next, total)) = job.epub.take() {
        let book = epub::Epub::open(&bytes)?;
        let mut budget = STEP_BYTES as isize;
        while next < total && budget > 0 {
            let (name, paras) = book.section(next)?;
            next += 1;
            budget -= paras.iter().map(String::len).sum::<usize>() as isize + 2000;
            if paras.is_empty() {
                continue;
            }
            match &mut job.open {
                // 目录里没名字的文件：接在上一章后面。书没有目录时一个文件一章。
                Some((_, cur)) if name.is_empty() && book.has_toc() => cur.extend(paras),
                _ => {
                    flush(job)?;
                    let title = if !name.is_empty() {
                        name
                    } else if paras[0].chars().count() <= 30 {
                        paras[0].clone()
                    } else {
                        format!("第 {} 节", job.titles.len() + 1)
                    };
                    job.open = Some((title, paras));
                }
            }
        }
        drop(book);
        if next < total {
            job.epub = Some((bytes, next, total));
            return Ok(false);
        }
        flush(job)?;
        return Ok(true);
    }
    let Some((bytes, mut feed)) = job.txt.take() else { return Ok(true) };
    let mut done = Vec::new();
    let end = feed.step(&bytes, STEP_BYTES, &mut done);
    for (title, paras) in done {
        write_chapter(job, title, paras)?;
    }
    if !end {
        job.txt = Some((bytes, feed));
    }
    Ok(end)
}

/// 定时器到了：收一步。没收完就再定一次。
fn import_tick(st: &mut State) {
    let Some(mut job) = st.job.take() else { return };
    match step(&mut job) {
        Ok(false) => {
            st.job = Some(job);
            host::after(0, "import");
        }
        Ok(true) if job.titles.is_empty() => {
            let file = job.file.clone();
            give_up(st, &file, anyhow!("里面没有字（可能整本都是图）"));
            scan_inbox(st);
        }
        Ok(true) => {
            finish(st, job);
            scan_inbox(st);
        }
        Err(e) => {
            for n in 0..job.titles.len() {
                let _ = host::data_delete(&chapter_key(&job.id, n));
            }
            let file = job.file.clone();
            give_up(st, &file, e);
            scan_inbox(st);
        }
    }
}

/// 一本收完了：上书架，删掉传来的原文件。
fn finish(st: &mut State, job: Job) {
    let _ = host::data_write(&toc_key(&job.id), &serde_json::to_vec(&job.titles).unwrap_or_default());
    let old = st.saved.shelf.iter().position(|b| b.id == job.id).map(|i| st.saved.shelf.remove(i));
    // 同一个文件再传一次：旧的那份多出来的章删掉，读到哪照旧（章数变了就从头）。
    let (mut at, mut offset) = (0, 0);
    if let Some(old) = old {
        for n in job.titles.len()..old.chapters {
            let _ = host::data_delete(&chapter_key(&job.id, n));
        }
        if old.chapters == job.titles.len() {
            (at, offset) = (old.at, old.offset);
        }
    }
    st.note = format!("收到《{}》，{} 章。", job.title, job.titles.len());
    host::log(&format!("收了《{}》：{} 章", job.title, job.titles.len()));
    if st.saved.reading.as_deref() == Some(&job.id) {
        // 正读着的这本换了：分好的页不算数了。
        st.toc = job.titles.clone();
        st.pages.clear();
    }
    st.saved.shelf.insert(0, Book { id: job.id, title: job.title, author: job.author, chapters: job.titles.len(), at, offset });
    let _ = host::data_delete(&job.file);
    st.saved.importing = None;
    save(st);
}

/// 这个文件收不了：删掉它，在书架上说一句为什么。
fn give_up(st: &mut State, file: &str, why: anyhow::Error) {
    host::log(&format!("{file} 收不了：{why:#}"));
    let _ = host::data_delete(file);
    st.saved.importing = None;
    save(st);
    st.note = format!("《{}》读不了：{why}。传来的文件已经删掉了。", stem(file));
}

// ───────────────────────── 读 ─────────────────────────

/// 打开在读的这本书的现在这一章。
fn load_chapter(st: &mut State) -> Result<()> {
    let Some(book) = current(st).cloned() else { bail!("还没选书") };
    let bytes = host::data_read(&chapter_key(&book.id, book.at)).ok_or_else(|| anyhow!("《{}》的这一章不见了。把这本书再传一次", book.title))?;
    st.paras = String::from_utf8_lossy(&bytes).lines().map(str::to_string).collect();
    st.pages = pagetext::paginate(&st.paras, st.saved.cols, st.saved.rows);
    Ok(())
}

fn page_index(st: &State) -> usize {
    let off = current(st).map(|b| b.offset).unwrap_or(0);
    st.pages.iter().rposition(|(start, _)| *start <= off).unwrap_or(0)
}

fn open_book(st: &mut State, id: &str) -> Result<()> {
    let i = st.saved.shelf.iter().position(|b| b.id == id).ok_or_else(|| anyhow!("书架上没有这本书"))?;
    // 刚打开的排到最前面。
    let book = st.saved.shelf.remove(i);
    st.saved.shelf.insert(0, book);
    st.saved.reading = Some(id.to_string());
    st.toc = host::data_read(&toc_key(id)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some(b) = current_mut(st) {
        b.at = b.at.min(b.chapters.saturating_sub(1));
    }
    load_chapter(st)?;
    save(st);
    Ok(())
}

/// 翻一页。到了章的头尾就换章。
fn turn(st: &mut State, forward: bool) -> Result<()> {
    if st.pages.is_empty() {
        load_chapter(st)?;
    }
    let i = page_index(st);
    let pages: Vec<usize> = st.pages.iter().map(|p| p.0).collect();
    let Some(b) = current_mut(st) else { bail!("还没选书") };
    if forward {
        if i + 1 < pages.len() {
            b.offset = pages[i + 1];
        } else if b.at + 1 < b.chapters {
            b.at += 1;
            b.offset = 0;
            load_chapter(st)?;
        }
    } else if i > 0 {
        b.offset = pages[i - 1];
    } else if b.at > 0 {
        b.at -= 1;
        b.offset = 0;
        load_chapter(st)?;
        // 往回翻到上一章：停在它的最后一页。
        let last = st.pages.last().map(|p| p.0).unwrap_or(0);
        if let Some(b) = current_mut(st) {
            b.offset = last;
        }
    }
    save(st);
    Ok(())
}

/// 把一本书从设备上删掉：每一章、目录、书架上的那一行。
fn remove_book(st: &mut State, id: &str) {
    let Some(i) = st.saved.shelf.iter().position(|b| b.id == id) else { return };
    let book = st.saved.shelf.remove(i);
    for n in 0..book.chapters {
        let _ = host::data_delete(&chapter_key(id, n));
    }
    let _ = host::data_delete(&toc_key(id));
    if st.saved.reading.as_deref() == Some(id) {
        st.saved.reading = None;
        st.toc.clear();
        st.paras.clear();
        st.pages.clear();
    }
    st.note = format!("《{}》删掉了。", book.title);
    save(st);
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

/// 第 i 页的第一段是不是接着上一页的半段。
fn starts_mid_paragraph(st: &State, i: usize) -> bool {
    let start = st.pages[i].0;
    let mut seen = 0;
    for p in &st.paras {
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

fn render(st: &State) -> Page {
    let (title, tree, spoken) = match &st.view {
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
                    if st.saved.reading.as_deref() == Some(&b.id) {
                        n = n.badge("在读");
                    }
                    n
                })
                .collect();
            let mut col = vec![Node::text("书架").size(Size::Large).bold()];
            if let Some(job) = &st.job {
                let progress = match (&job.epub, &job.txt) {
                    (Some((_, next, total)), _) => format!("在收《{}》：{} / {}", job.title, next, total),
                    (_, Some((bytes, feed))) => format!("在收《{}》：{}%", job.title, feed.at * 100 / bytes.len().max(1)),
                    _ => format!("在收《{}》…", job.title),
                };
                col.push(Node::text(progress).tone(Tone::Accent));
            } else if !st.note.is_empty() {
                col.push(Node::text(st.note.clone()).tone(Tone::Accent));
            }
            if rows.is_empty() {
                col.push(Node::text("书架是空的。").tone(Tone::Soft));
                col.push(
                    Node::text("书从控制台传：在电脑或手机的浏览器里打开这台设备的控制台，在 app 那一栏找到「读书」，点「传文件」，选 EPUB 或 TXT。传完书就在这里。")
                        .tone(Tone::Soft),
                );
            } else {
                col.push(Node::group(None, rows));
            }
            col.push(Node::fill());
            col.push(
                Node::text(format!("第 {} 页，共 {} 页 · {} 本 · 书从控制台的「传文件」来", page + 1, total, st.saved.shelf.len()))
                    .size(Size::Small)
                    .tone(Tone::Faint),
            );
            col.push(pager(page, total, "shelf_prev", "shelf_next"));
            ("书架", Node::col(col), format!("书架上有 {} 本书。", st.saved.shelf.len()))
        }
        View::Reader => {
            let b = current(st).cloned().unwrap_or_default();
            let ch = st.toc.get(b.at).cloned().unwrap_or_default();
            let i = page_index(st);
            let paras = st.pages.get(i).map(|p| p.1.clone()).unwrap_or_default();
            let mut col = vec![Node::row(vec![
                Node::text(ch).size(Size::Small).tone(Tone::Faint),
                Node::fill(),
                Node::choice(&[("书架", "shelf"), ("目录", "toc"), ("排版", "format"), ("删这本", "remove")], ""),
            ])];
            // 一段的开头空两个字。接着上一页的那半段不空。
            let continued = i > 0 && st.pages.get(i).is_some_and(|p| p.0 > 0) && starts_mid_paragraph(st, i);
            for (n, p) in paras.iter().enumerate() {
                let text = if n == 0 && continued { p.clone() } else { format!("\u{3000}\u{3000}{p}") };
                col.push(Node::text(text).size(Size::Large));
            }
            col.push(Node::fill());
            col.push(
                Node::text(format!("{} · 第 {} 章，共 {} 章 · 这章第 {} 页，共 {} 页", b.title, b.at + 1, b.chapters, i + 1, st.pages.len().max(1)))
                    .size(Size::Small)
                    .tone(Tone::Faint),
            );
            let mut row = Vec::new();
            if i > 0 || b.at > 0 {
                row.push(Node::button("上一页", "prev"));
            }
            if i + 1 < st.pages.len() || b.at + 1 < b.chapters {
                row.push(Node::button("下一页", "next").primary());
            }
            col.push(Node::row(row));
            ("阅读", Node::col(col).gap(Gap::Small), paras.join(""))
        }
        View::Toc { page } => {
            let b = current(st).cloned().unwrap_or_default();
            let total = st.toc.len().div_ceil(TOC_ROWS).max(1);
            let page = (*page).min(total - 1);
            let rows: Vec<Node> = st
                .toc
                .iter()
                .enumerate()
                .skip(page * TOC_ROWS)
                .take(TOC_ROWS)
                .map(|(i, c)| {
                    let n = Node::item(c.clone()).key(format!("ch:{i}"));
                    if i == b.at {
                        n.badge("在读")
                    } else {
                        n
                    }
                })
                .collect();
            (
                "目录",
                Node::col(vec![
                    Node::row(vec![Node::text(b.title.clone()).size(Size::Large).bold(), Node::fill(), Node::choice(&[("回去读", "back")], "")]),
                    Node::group(None, rows),
                    Node::fill(),
                    Node::text(format!("第 {} 页，共 {} 页 · {} 章", page + 1, total, st.toc.len())).size(Size::Small).tone(Tone::Faint),
                    pager(page, total, "toc_prev", "toc_next"),
                ]),
                format!("{}的目录，一共 {} 章。", b.title, st.toc.len()),
            )
        }
        View::Format => (
            "排版",
            Node::col(vec![
                Node::row(vec![Node::text("排版").size(Size::Large).bold(), Node::fill(), Node::choice(&[("回去读", "back")], "")]),
                Node::text("字的大小归系统。这里调一页放多少字。一页没放满，就加；字被切掉了，就减。").tone(Tone::Soft),
                Node::text(format!("一行 {} 个字", st.saved.cols)).size(Size::Large),
                Node::row(vec![Node::button("少一个", "cols-"), Node::button("多一个", "cols+")]),
                Node::text(format!("一页 {} 行", st.saved.rows)).size(Size::Large),
                Node::row(vec![Node::button("少一行", "rows-"), Node::button("多一行", "rows+")]),
                Node::fill(),
            ]),
            format!("一行 {} 个字，一页 {} 行。", st.saved.cols, st.saved.rows),
        ),
        View::Remove => {
            let b = current(st).cloned().unwrap_or_default();
            (
                "删书",
                Node::col(vec![
                    Node::text(format!("删掉《{}》？", b.title)).size(Size::Title).bold(),
                    Node::text("书和读到哪都从这台设备上删掉。想再读，要再传一次。").tone(Tone::Soft),
                    Node::fill(),
                    Node::row(vec![Node::button("不删", "back").primary(), Node::button("删掉", "remove_yes")]),
                ]),
                format!("要删掉{}吗？", b.title),
            )
        }
        View::Error { text } => (
            "出错了",
            Node::col(vec![
                Node::text("没做成").size(Size::Title).bold(),
                Node::text(text.clone()).tone(Tone::Soft),
                Node::fill(),
                Node::row(vec![Node::button("回书架", "shelf").primary()]),
            ]),
            text.clone(),
        ),
    };
    Page::new(PAGE, title, tree).with_spoken(spoken)
}

fn show(st: &State) {
    host::page(render(st));
}

fn fail(st: &mut State, e: anyhow::Error) {
    st.view = View::Error { text: e.to_string() };
}

fn on_action(st: &mut State, key: &str, item: Option<&str>) {
    let r: Result<()> = (|| {
        match (key, item) {
            ("shelf", _) => st.view = View::Shelf { page: 0 },
            ("shelf_prev" | "shelf_next", _) => {
                if let View::Shelf { page } = &mut st.view {
                    *page = if key == "shelf_next" { *page + 1 } else { page.saturating_sub(1) };
                }
            }
            ("toc", _) => {
                let at = current(st).map(|b| b.at).unwrap_or(0);
                st.view = View::Toc { page: at / TOC_ROWS };
            }
            ("toc_prev" | "toc_next", _) => {
                if let View::Toc { page } = &mut st.view {
                    *page = if key == "toc_next" { *page + 1 } else { page.saturating_sub(1) };
                }
            }
            ("format", _) => st.view = View::Format,
            ("remove", _) => st.view = View::Remove,
            ("remove_yes", _) => {
                if let Some(id) = st.saved.reading.clone() {
                    remove_book(st, &id);
                }
                st.view = View::Shelf { page: 0 };
            }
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
                    st.note.clear();
                    open_book(st, id)?;
                    st.view = View::Reader;
                } else if let Some(i) = k.strip_prefix("ch:").and_then(|i| i.parse::<usize>().ok()) {
                    if let Some(b) = current_mut(st) {
                        b.at = i.min(b.chapters.saturating_sub(1));
                        b.offset = 0;
                    }
                    load_chapter(st)?;
                    save(st);
                    st.view = View::Reader;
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

/// 系统转来的事。用原始的 JSON：传来文件的事（`file`）qapp 的 `Event` 里还没有。
fn on_event(v: &Value) {
    match v["kind"].as_str() {
        Some("action") => {
            let key = v["key"].as_str().unwrap_or("").to_string();
            let item = v["item"].as_str().map(str::to_string);
            with(|st| on_action(st, &key, item.as_deref()));
        }
        // 人从控制台传来一个文件（qingos 的 ADR 0061）。不看事件里的名字：数据目录里有什么收什么。
        Some("file") => with(|st| {
            scan_inbox(st);
            if matches!(st.view, View::Shelf { .. }) {
                show(st);
            }
        }),
        Some("timer") if v["tag"].as_str() == Some("import") => with(|st| {
            import_tick(st);
            // 人在读别的书时不打断他：只有停在书架上才换页。
            if matches!(st.view, View::Shelf { .. }) {
                show(st);
            }
        }),
        _ => {}
    }
}

/// 起来的时候交第一页：有在读的书就接着读，没有给书架。顺便看看有没有上次没收完的文件。
fn first_page() {
    // 家上的按钮要有一张钉着的卡才算有内容：没有的话，系统不用这个 app 的版面。
    host::push(Card::text("点开看书架，接着读", "").with_title("读书").with_ref(PAGE).pinned());
    with(|st| {
        scan_inbox(st);
        st.view = match st.saved.reading.clone() {
            Some(id) if open_book(st, &id).is_ok() => View::Reader,
            _ => View::Shelf { page: 0 },
        };
        show(st);
    });
}

// ───────────────────────── 能力 ─────────────────────────

struct Shelf;
impl Capability for Shelf {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new("reader.shelf", "看读书的书架：传进来的书", json!({ "type": "object", "properties": {} }))
            .risk(Risk::Local)
            .preview("看读书的书架")
            .intent("读书 书架")
            .intent("打开 读书")
    }
    fn call(&self, _args: Value) -> Result<Outcome> {
        with(|st| {
            st.view = View::Shelf { page: 0 };
            show(st);
            let items: Vec<ListItem> =
                st.saved.shelf.iter().take(8).map(|b| ListItem::new(b.title.clone()).secondary(b.author.clone()).key(format!("book:{}", b.id))).collect();
            let n = st.saved.shelf.len();
            let titles: Vec<&str> = st.saved.shelf.iter().take(3).map(|b| b.title.as_str()).collect();
            let spoken = if n == 0 { "书架是空的。".to_string() } else { format!("书架上有{}本书，最近读的是{}。", spoken::cn_num(n as u64), titles.join("、")) };
            Ok(Outcome::with_card(json!({ "books": st.saved.shelf }), format!("看了读书的书架：{n} 本"), Effect::None, Card::list("书架", items, spoken)))
        })
    }
}

struct Open;
impl Capability for Open {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "reader.open",
            "打开读书的书架上的一本书接着读",
            json!({ "type": "object", "properties": { "title": { "type": "string", "description": "书名，或者书名里的几个字。不写就是上次读的那本" } } }),
        )
        .risk(Risk::Local)
        .preview("打开读书里的{title|上次读的书}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let want = args["title"].as_str().unwrap_or("").trim().trim_matches(['《', '》']).to_string();
        with(|st| {
            let shelf = &st.saved.shelf;
            let book = if want.is_empty() {
                shelf.first()
            } else {
                shelf.iter().find(|b| b.title == want).or_else(|| shelf.iter().find(|b| b.title.contains(&want)))
            };
            let Some(book) = book.cloned() else { bail!("书架上没有这本书") };
            open_book(st, &book.id)?;
            st.view = View::Reader;
            show(st);
            let ch = current(st).and_then(|b| st.toc.get(b.at)).cloned().unwrap_or_default();
            Ok(Outcome::with_card(
                json!({ "book": book.title, "chapter": ch }),
                format!("打开了《{}》", book.title),
                Effect::None,
                Card::text(format!("《{}》\n{}", book.title, ch), format!("打开了{}，读到{}。", book.title, ch)),
            ))
        })
    }
}

struct Turn;
impl Capability for Turn {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new("reader.turn", "读书翻一页", json!({ "type": "object", "properties": { "back": { "type": "boolean", "description": "true 是往回翻" } } }))
            .risk(Risk::Local)
            .preview("读书翻页")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let back = args["back"].as_bool().unwrap_or(false);
        with(|st| {
            turn(st, !back)?;
            st.view = View::Reader;
            show(st);
            let i = page_index(st);
            Ok(Outcome::silent(json!({ "page": i + 1, "pages": st.pages.len() }), "读书翻了一页", Effect::None))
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
