//! 读书：读自己传进来的书（EPUB、TXT、MOBI、AZW3）。书从控制台传（qingos 的 ADR 0061），不联网。
//!
//! 界面照 qingos 的 ADR 0062 写，和微信读书（apps/weread）的做法一样：
//! - 三页：`shelf`（书架）、`reader?book=<编号>`（读）、`toc?book=<编号>`（目录）。
//! - 系统随时来要任何一个地址的页。app 只凭地址和存着的数据交，不记「现在显示的是哪一页」。
//! - 页头、回、翻屏、「稍等」「再试」都是系统画的。清单和长文字自己处理放不下。
//! - 人点的按钮只做两件事：去某一页，或调一个能力。
//!
//! 和微信读书不一样的只有书从哪来：传进来的文件叫 `in-<文件名>`，收的时候拆成一章一个文件，原文件删掉。
//!
//! 数据目录里的文件：
//! - `state.json`：书架、每本书读到哪。
//! - `<书的编号>-toc`：这本书每一章的名字（JSON 数组）。
//! - `<书的编号>-<四位数>`：一章的正文，一行一段。四位数从 0000 数起。
//!
//! 章的编号是给人和 agent 看的：从 1 数起，第 3 章的编号是 `3`。

mod epub;
mod mobi;
mod txt;
mod zip;

use qapp::prelude::*;
use std::sync::Mutex;

/// 控制台传来的文件的名字都以它开头。
const INBOX: &str = "in-";
/// 收书时一步最多解多少字节的正文。系统等 app 的一次调用最多等 30 秒。
const STEP_BYTES: usize = 200_000;

// ───────────────────────── 存着的数据 ─────────────────────────

fn is_zero(n: &usize) -> bool {
    *n == 0
}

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
    /// 位置：这一章的第几段的第几个字。长文字的控件报什么，这里原样存什么。
    #[serde(default)]
    para: u32,
    #[serde(default)]
    ch: u32,
    /// 这本书读了百分之几。
    #[serde(default)]
    pct: u8,
    /// 最后一次读的时间。0 是还没读过。
    #[serde(default)]
    when: i64,
    /// 旧数据的位置：这一章的第几个字。读进来时换成段和字，以后不再写。
    #[serde(default, skip_serializing_if = "is_zero")]
    offset: usize,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    /// 最近读的、最近收的在前。
    #[serde(default)]
    shelf: Vec<Book>,
    /// 在读哪一本：书的编号。
    #[serde(default)]
    reading: Option<String>,
    /// 正在收哪个文件、试了几次。收到一半 app 死了（文件太大）的，第三次不再试。
    #[serde(default)]
    importing: Option<(String, u8)>,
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
    /// MOBI、AZW3：整个文件，解到哪了，和没有目录的书照章名分章时攒着的。
    mobi: Option<(Vec<u8>, mobi::Feed, txt::Feed)>,
    /// EPUB 里攒着的一章：名字和段。目录里没名字的文件接在它后面。
    open: Option<(String, Vec<String>)>,
    /// 写好的每一章的名字。
    titles: Vec<String>,
}

struct State {
    saved: Saved,
    job: Option<Job>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(|| {
        let mut saved: Saved = host::data_read("state.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let moved = migrate(&mut saved);
        let st = State { saved, job: None };
        if moved {
            save(&st);
        }
        st
    });
    f(st)
}

/// 旧数据的位置是「这一章的第几个字」，没有百分比和时间。把它换成段和字。回 true 是改了。
/// 那一章的文件没了就落到这一章的开头。
fn migrate(saved: &mut Saved) -> bool {
    let reading = saved.reading.clone();
    let mut moved = false;
    for b in &mut saved.shelf {
        let old = b.when == 0 && (b.offset > 0 || b.at > 0 || reading.as_deref() == Some(b.id.as_str()));
        if !old {
            continue;
        }
        b.at = b.at.min(b.chapters.saturating_sub(1));
        let title = toc_of(&b.id).and_then(|t| t.get(b.at).cloned()).unwrap_or_default();
        let raw = raw_paras(&b.id, b.at).unwrap_or_default();
        // 旧的字数把开头的章名那一段也算在里面。现在章名不算正文。
        let had_title = raw.len() > 1 && raw[0] == title.trim();
        let (para, ch) = match locate(&raw, b.offset) {
            (0, _) if had_title => (0, 0),
            (p, c) if had_title => (p - 1, c),
            at => at,
        };
        let paras = without_title(raw, &title);
        let total: usize = paras.iter().map(|p| p.chars().count()).sum();
        b.para = para;
        b.ch = ch;
        b.pct = percent(b.at, b.chapters, chars_before(&paras, para, ch), total);
        b.offset = 0;
        b.when = 1;
        moved = true;
    }
    moved
}

fn save(st: &State) {
    if let Ok(b) = serde_json::to_vec(&st.saved) {
        let _ = host::data_write("state.json", &b);
    }
}

fn now() -> i64 {
    host::now().0
}

fn chapter_key(id: &str, n: usize) -> String {
    format!("{id}-{n:04}")
}

fn toc_key(id: &str) -> String {
    format!("{id}-toc")
}

fn reader_addr(id: &str) -> String {
    Address::new("reader").with("book", id).tail()
}

fn remove_addr(id: &str) -> String {
    Address::new("remove").with("book", id).tail()
}

fn toc_addr(id: &str) -> String {
    Address::new("toc").with("book", id).tail()
}

/// 章的编号：从 1 数起。
fn number(at: usize) -> String {
    (at + 1).to_string()
}

fn book_of(st: &State, id: &str) -> Option<Book> {
    st.saved.shelf.iter().find(|b| b.id == id).cloned()
}

/// 一本书每一章的名字。
fn toc_of(id: &str) -> Option<Vec<String>> {
    let b = host::data_read(&toc_key(id))?;
    serde_json::from_slice(&b).ok()
}

/// 存着的一章，分成段。
fn raw_paras(id: &str, at: usize) -> Option<Vec<String>> {
    let b = host::data_read(&chapter_key(id, at))?;
    Some(String::from_utf8_lossy(&b).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// 开头和章名一样的那一段不要：章名由长文字的控件画。
fn without_title(mut paras: Vec<String>, title: &str) -> Vec<String> {
    if paras.len() > 1 && paras[0] == title.trim() {
        paras.remove(0);
    }
    paras
}

/// 一章的正文：全部的段。
fn chapter_paras(id: &str, at: usize, title: &str) -> Option<Vec<String>> {
    Some(without_title(raw_paras(id, at)?, title))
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
    (((at as f64 + frac) / n.max(1) as f64) * 100.0).floor().clamp(0.0, 100.0) as u8
}

/// 人说的一本书：书的编号、书名，或者书名里的几个字。
fn find_book(st: &State, want: &str) -> Option<Book> {
    let want = want.trim().trim_matches(['《', '》']);
    let shelf = &st.saved.shelf;
    shelf
        .iter()
        .find(|b| b.id == want)
        .or_else(|| shelf.iter().find(|b| b.title == want))
        .or_else(|| shelf.iter().find(|b| !want.is_empty() && b.title.contains(want)))
        .cloned()
}

/// 人说的一章：章的编号、章名，或者章名里的几个字。回的是从 0 数的第几章。
fn find_chapter(toc: &[String], want: &str) -> Option<usize> {
    let want = want.trim();
    if let Ok(k) = want.parse::<usize>() {
        return (1..=toc.len()).contains(&k).then(|| k - 1);
    }
    toc.iter().position(|t| t == want).or_else(|| toc.iter().position(|t| !want.is_empty() && t.contains(want)))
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

/// 告诉人收到了一本书。
fn card_received(title: &str, chapters: usize) -> Card {
    let text = format!("《{title}》收到了，一共 {chapters} 章。它在读书的书架上。");
    Card::text(text.clone(), text).with_title("读书")
}

/// 告诉人一个文件收不了。
fn card_refused(title: &str, why: &str) -> Card {
    let text = format!("《{title}》读不了：{why}。传来的文件已经删除。");
    Card::text(text.clone(), text).with_title("读书")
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
                // 书架的页的状态变成在等。
                qapp::changed("shelf");
            }
            Err(e) => give_up(st, &file, e),
        }
    }
}

fn start(file: &str) -> Result<Job> {
    let bytes = host::data_read(file).ok_or_else(|| anyhow!("文件读不出来"))?;
    let name = file.strip_prefix(INBOX).unwrap_or(file);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let mut job = Job { file: file.to_string(), id: book_id(name), title: stem(file), author: String::new(), epub: None, txt: None, mobi: None, open: None, titles: vec![] };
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
        "mobi" | "azw3" | "azw" | "prc" => {
            let feed = mobi::Feed::new(&bytes)?;
            if !feed.title.is_empty() {
                job.title = feed.title.clone();
            }
            job.author = feed.author.clone();
            job.mobi = Some((bytes, feed, txt::Feed::lines()));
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

/// 收下一节。`joins`：这一节没名字时接在上一章后面（书有目录时，目录里没名字的是上一章的后半截）。
/// 不接的、又没名字的，一节一章，名字用第一行。
fn add_section(job: &mut Job, name: String, paras: Vec<String>, joins: bool) -> Result<()> {
    match &mut job.open {
        Some((_, cur)) if name.is_empty() && joins => cur.extend(paras),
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
            add_section(job, name, paras, book.has_toc())?;
        }
        drop(book);
        if next < total {
            job.epub = Some((bytes, next, total));
            return Ok(false);
        }
        flush(job)?;
        return Ok(true);
    }
    if let Some((bytes, mut feed, mut lines)) = job.mobi.take() {
        let mut done = Vec::new();
        let end = feed.step(&bytes, STEP_BYTES, &mut done)?;
        let mut chapters = Vec::new();
        for s in done {
            if feed.flat() {
                // 没有目录、也没分节：照「第几章」这样的行分，和 TXT 一样。
                for p in &s.paras {
                    lines.line(p, &mut chapters);
                }
            } else {
                add_section(job, s.name, s.paras, s.more || feed.has_toc())?;
            }
        }
        if end {
            lines.end(&mut chapters);
        }
        for (title, paras) in chapters {
            write_chapter(job, title, paras)?;
        }
        if !end {
            job.mobi = Some((bytes, feed, lines));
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

/// 一本收完了：上书架，删掉传来的原文件，推一张卡告诉人。
fn finish(st: &mut State, job: Job) {
    let n = job.titles.len();
    let _ = host::data_write(&toc_key(&job.id), &serde_json::to_vec(&job.titles).unwrap_or_default());
    let old = st.saved.shelf.iter().position(|b| b.id == job.id).map(|i| st.saved.shelf.remove(i));
    // 同一个文件再传一次：旧的那份多出来的章删掉。章数没变，读到哪照旧；变了就从头。
    let mut book = Book::default();
    let replaced = old.is_some();
    if let Some(old) = old {
        for k in n..old.chapters {
            let _ = host::data_delete(&chapter_key(&job.id, k));
        }
        if old.chapters == n {
            book = old;
        }
    }
    host::log(&format!("收了《{}》：{n} 章", job.title));
    host::push(card_received(&job.title, n));
    book.id = job.id.clone();
    book.title = job.title;
    book.author = job.author;
    book.chapters = n;
    st.saved.shelf.insert(0, book);
    let _ = host::data_delete(&job.file);
    st.saved.importing = None;
    save(st);
    qapp::changed("shelf");
    if replaced {
        // 这本书以前就在书架上：它的两页的内容换了。
        qapp::changed(&reader_addr(&job.id));
        qapp::changed(&toc_addr(&job.id));
    }
}

/// 这个文件收不了：删掉它，推一张卡告诉人为什么。
fn give_up(st: &mut State, file: &str, why: anyhow::Error) {
    host::log(&format!("{file} 收不了：{why:#}"));
    let _ = host::data_delete(file);
    st.saved.importing = None;
    save(st);
    host::push(card_refused(&stem(file), &why.to_string()));
    qapp::changed("shelf");
}

// ───────────────────────── 位置 ─────────────────────────

/// 换到第 `i` 章（从 0 数）。位置回到开头。
/// `back` 是从后一章往前翻过来的：位置存成「段落数，0」。系统看到位置超出，就显示最后一屏，再把真的位置报回来。
fn set_chapter(b: &mut Book, i: usize, back: bool, toc: &[String]) {
    b.at = i;
    b.ch = 0;
    b.para = 0;
    if back {
        let title = toc.get(i).map(String::as_str).unwrap_or("");
        b.para = chapter_paras(&b.id, i, title).map_or(0, |p| p.len() as u32);
    } else {
        b.pct = percent(i, b.chapters, 0, 1);
    }
    b.when = now().max(1);
}

/// 长文字的控件报的位置：这一屏从哪里开始（`at`），到哪里结束（`end`）。
fn on_position(st: &mut State, page: &str, name: &str, at: (u32, u32), end: (u32, u32)) {
    let a = Address::local(page);
    if a.page != "reader" {
        return;
    }
    let Some(id) = a.get("book").map(str::to_string) else { return };
    let Some(i) = st.saved.shelf.iter().position(|b| b.id == id) else { return };
    let b = &mut st.saved.shelf[i];
    // 报的不是现在这一章：是换章以前的那一屏晚到了，不要。
    if name != number(b.at) {
        return;
    }
    let title = toc_of(&id).and_then(|t| t.get(b.at).cloned()).unwrap_or_default();
    let paras = chapter_paras(&id, b.at, &title).unwrap_or_default();
    let total: usize = paras.iter().map(|p| p.chars().count()).sum();
    // 进度算到这一屏的末尾：屏上的字人都看到了。
    let pct = percent(b.at, b.chapters, chars_before(&paras, end.0, end.1), total);
    let moved = pct != b.pct;
    // 控件报什么就存什么：交页时原样写回去，控件就不重画。
    b.para = at.0;
    b.ch = at.1;
    b.pct = pct;
    b.when = now().max(1);
    if st.saved.reading.as_deref() != Some(id.as_str()) {
        // 换了一本读：它排到书架最前面，标成在读。
        let book = st.saved.shelf.remove(i);
        st.saved.shelf.insert(0, book);
        st.saved.reading = Some(id.clone());
        qapp::changed("shelf");
    }
    save(st);
    // 页脚的百分比变了才说。电子纸刷一次很慢。
    if moved {
        qapp::changed(page);
    }
}

/// 把一本书从设备上删掉：每一章、目录、书架上的那一条、读到哪。
fn remove_book(st: &mut State, id: &str) {
    let Some(i) = st.saved.shelf.iter().position(|b| b.id == id) else { return };
    let book = st.saved.shelf.remove(i);
    for n in 0..book.chapters {
        let _ = host::data_delete(&chapter_key(id, n));
    }
    let _ = host::data_delete(&toc_key(id));
    if st.saved.reading.as_deref() == Some(id) {
        st.saved.reading = None;
    }
    host::log(&format!("删了《{}》", book.title));
    save(st);
}

// ───────────────────────── 页 ─────────────────────────

/// 书架上一本书靠右的那几个字。
fn shelf_note(st: &State, b: &Book) -> String {
    if b.pct >= 100 {
        "读完了".into()
    } else if st.saved.reading.as_deref() == Some(b.id.as_str()) {
        format!("在读 · {}%", b.pct)
    } else if b.when == 0 {
        "还没读".into()
    } else {
        format!("读了 {}%", b.pct)
    }
}

const HOW_TO_ADD: &str = "书架上还没有书。在电脑或手机的浏览器里打开这台设备的控制台，在 app 那一栏找到「读书」，点「传文件」，选 EPUB 或 TXT 的书。";

fn shelf_page(st: &State) -> Page {
    let entries: Vec<Entry> = st
        .saved
        .shelf
        .iter()
        .map(|b| {
            let mut e = Entry::new(b.title.clone())
                .note(shelf_note(st, b))
                .mark(st.saved.reading.as_deref() == Some(b.id.as_str()))
                .go(reader_addr(&b.id));
            if !b.author.is_empty() {
                e = e.sub(b.author.clone());
            }
            e
        })
        .collect();
    let n = entries.len();
    let spoken = match st.saved.shelf.first() {
        Some(b) => format!("书架上有 {n} 本书。第一本是《{}》。", b.title),
        None => "书架上还没有书。在控制台里给读书传 EPUB 或 TXT 的书。".to_string(),
    };
    let page = Page::new("", "书架", Node::list(entries).empty(HOW_TO_ADD).unit("本")).with_spoken(spoken);
    // 正在收一本书：页的状态是在等。书架上已有的书照常能点。
    match &st.job {
        Some(job) => page.with_state(PageState::Waiting { text: format!("在收《{}》。", job.title) }),
        None => page,
    }
}

/// 阅读页：这本书现在这一章全部的段，交给长文字的控件。书解不开、文件没了：页的状态是出错。
fn reader_page(st: &State, a: &Address) -> Page {
    let id = a.get("book").unwrap_or("").to_string();
    let Some(mut b) = book_of(st, &id) else {
        return Page::failed("读书", "没有这本书\n书架上没有这本书。回书架看一下。").with_parent("shelf");
    };
    let again = "在控制台里把这本书再传一次。";
    let Some(toc) = toc_of(&id).filter(|t| !t.is_empty()) else {
        return Page::failed(&b.title, format!("这本书打不开\n《{}》的目录不见了。{again}", b.title)).with_parent("shelf");
    };
    b.at = b.at.min(toc.len() - 1);
    let Some(paras) = chapter_paras(&id, b.at, &toc[b.at]) else {
        let text = format!("这本书打不开\n《{}》的「{}」这一章不见了。{again}", b.title, toc[b.at]);
        return Page::failed(&b.title, text).with_parent("shelf");
    };
    let n = toc.len();
    let title = toc[b.at].clone();
    let turn = |to: &str| Do::call("reader.chapter", json!({ "book": id, "to": to }));
    let text = Node::long_text(number(b.at), paras, b.para, b.ch)
        .titled(title.clone())
        .edges((b.at > 0).then(|| turn("prev")), (b.at + 1 < n).then(|| turn("next")));
    let foot = Node::row(vec![
        Node::text(title.clone()).size(Size::Small).tone(Tone::Soft),
        Node::fill(),
        Node::text(format!("{}%", b.pct)).size(Size::Small).tone(Tone::Soft),
    ]);
    Page::new("", &b.title, Node::col(vec![text, foot]).gap(Gap::None))
        .with_parent("shelf")
        .bare()
        .hand(vec![
            Node::link("目录", toc_addr(&id)),
            Node::progress(b.pct as f32 / 100.0).label(format!("第 {} 章，共 {n} 章", b.at + 1)),
            // 删了找不回来，点屏的按钮系统不再问（ADR 0062 第 13 条）。所以这个按钮先去一页，在那一页才删。
            Node::link("删除这本书", remove_addr(&id)),
        ])
        .with_spoken(format!("《{}》，{}，读了 {}%。", b.title, title, b.pct))
}

/// 删书以前的一页：写清楚删什么、找不找得回来。两个按钮：删除、不删除。
fn remove_page(st: &State, a: &Address) -> Page {
    let id = a.get("book").unwrap_or("").to_string();
    let Some(b) = book_of(st, &id) else {
        return Page::failed("删除这本书", "没有这本书\n书架上没有这本书。回书架看一下。").with_parent("shelf");
    };
    Page::new(
        "",
        "删除这本书",
        Node::col(vec![
            Node::text(format!("删除《{}》？", b.title)).size(Size::Large).bold(),
            Node::text("书的文件和读到哪都会删除。删了找不回来，要读就再传一次。"),
            Node::action("删除", "reader.delete", json!({ "book": id })),
            Node::link("不删除", reader_addr(&id)),
        ]),
    )
    .with_parent(reader_addr(&id))
    .with_spoken(format!("要删除《{}》吗？删了找不回来。", b.title))
}

fn toc_page(st: &State, a: &Address) -> Page {
    let id = a.get("book").unwrap_or("").to_string();
    let Some(b) = book_of(st, &id) else {
        return Page::failed("目录", "没有这本书\n书架上没有这本书。回书架看一下。").with_parent("shelf");
    };
    let toc = toc_of(&id).unwrap_or_default();
    let n = toc.len();
    let entries: Vec<Entry> = toc
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let e = Entry::new(t.clone()).mark(i == b.at).call("reader.chapter", json!({ "book": id, "to": number(i) }));
            if i == b.at {
                e.note("在读")
            } else {
                e
            }
        })
        .collect();
    let about = if b.author.is_empty() { format!("{n} 章") } else { format!("{} · {n} 章", b.author) };
    Page::new(
        "",
        "目录",
        Node::col(vec![
            Node::row(vec![
                Node::text(b.title.clone()).size(Size::Large).bold(),
                Node::fill(),
                Node::text(about).size(Size::Small).tone(Tone::Soft),
            ]),
            Node::list(entries).empty("这本书的目录不见了。在控制台里把这本书再传一次。").unit("章"),
        ]),
    )
    .with_parent(reader_addr(&id))
    .with_spoken(format!("《{}》的目录，一共 {n} 章。", b.title))
}

// ───────────────────────── 事件 ─────────────────────────

/// 系统转来的事。用原始的 JSON：传来文件的事（`file`）qapp 的 `Event` 里还没有。
fn on_event(v: &Value) {
    with(|st| match v["kind"].as_str() {
        // 人从控制台传来一个文件（qingos 的 ADR 0061）。不看事件里的名字：数据目录里有什么收什么。
        Some("file") => scan_inbox(st),
        Some("timer") if v["tag"].as_str() == Some("import") => import_tick(st),
        Some("position") => {
            if let Event::Position { page, name, para, ch, end_para, end_ch } = Event::parse(v) {
                on_position(st, &page, &name, (para, ch), (end_para, end_ch));
            }
        }
        _ => {}
    });
}

// ───────────────────────── 能力 ─────────────────────────

struct ShelfCap;
impl Capability for ShelfCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new("reader.shelf", "看读书的书架：人传进来的书，每本读到哪", json!({ "type": "object", "properties": {} }))
            .risk(Risk::Local)
            .preview("看读书的书架")
            .intent("读书 书架")
    }
    fn call(&self, _args: Value) -> Result<Outcome> {
        with(|st| {
            let shelf = &st.saved.shelf;
            let books: Vec<Value> = shelf
                .iter()
                .map(|b| {
                    json!({
                        "id": b.id, "title": b.title, "author": b.author,
                        "chapters": b.chapters, "chapter": number(b.at), "pct": b.pct,
                        "reading": st.saved.reading.as_deref() == Some(b.id.as_str()),
                    })
                })
                .collect();
            let items: Vec<ListItem> = shelf.iter().take(8).map(|b| ListItem::new(b.title.clone()).secondary(b.author.clone())).collect();
            let n = shelf.len();
            let titles: Vec<&str> = shelf.iter().take(3).map(|b| b.title.as_str()).collect();
            let spoken = if n == 0 {
                "读书的书架上还没有书。".to_string()
            } else {
                format!("读书的书架上有{}本书，前面的是{}。", spoken::cn_num(n as u64), titles.join("、"))
            };
            Ok(Outcome::with_card(json!({ "books": books }), format!("看了读书的书架：{n} 本"), Effect::None, Card::list("书架", items, spoken)))
        })
    }
}

struct Open;
impl Capability for Open {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "reader.open",
            "打开读书的书架上的一本书接着读",
            json!({ "type": "object", "properties": {
                "book": { "type": "string", "description": "书的编号、书名，或者书名里的几个字。不写就是在读的那本" },
                "chapter": { "type": "string", "description": "去哪一章：章的编号（从 1 数），或者章名里的几个字。不写就接着上次的地方" }
            } }),
        )
        .risk(Risk::Local)
        .preview("打开读书里的{book|在读的书}")
        .intent("读 本地 的 {book:text}")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let want = args["book"].as_str().unwrap_or("").trim().to_string();
        let chapter = match &args["chapter"] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        with(|st| {
            let book = if want.is_empty() {
                st.saved.reading.clone().and_then(|id| book_of(st, &id)).or_else(|| st.saved.shelf.first().cloned())
            } else {
                find_book(st, &want)
            };
            let Some(book) = book else { bail!("读书的书架上没有这本书。") };
            if !chapter.is_empty() {
                let toc = toc_of(&book.id).unwrap_or_default();
                let Some(i) = find_chapter(&toc, &chapter) else { bail!("《{}》里没有这一章。", book.title) };
                if let Some(b) = st.saved.shelf.iter_mut().find(|b| b.id == book.id) {
                    set_chapter(b, i, false, &toc);
                }
                save(st);
                qapp::changed(&toc_addr(&book.id));
            }
            qapp::go(&reader_addr(&book.id));
            Ok(Outcome::silent(json!({ "book": book.title, "id": book.id }), format!("打开了《{}》", book.title), Effect::None))
        })
    }
}

struct ChapterCap;
impl Capability for ChapterCap {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "reader.chapter",
            "读书里换到一本书的另一章",
            json!({ "type": "object", "required": ["book", "to"], "properties": {
                "book": { "type": "string", "description": "书的编号" },
                "to": { "type": "string", "description": "next 是下一章，prev 是上一章，别的是章的编号（从 1 数）" }
            } }),
        )
        .risk(Risk::Local)
        .preview("读书换一章")
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        let id = args["book"].as_str().unwrap_or("").to_string();
        let to = match &args["to"] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        with(|st| {
            let Some(b) = st.saved.shelf.iter_mut().find(|b| b.id == id) else { bail!("读书的书架上没有这本书。") };
            let toc = toc_of(&id).unwrap_or_default();
            let n = toc.len();
            if n == 0 {
                bail!("《{}》的目录不见了。", b.title);
            }
            let at = b.at.min(n - 1);
            let (i, back) = match to.as_str() {
                "next" if at + 1 < n => (at + 1, false),
                "next" => bail!("已经是最后一章了。"),
                // 往前翻到上一章：人要看到它的最后一屏。
                "prev" if at > 0 => (at - 1, true),
                "prev" => bail!("已经是第一章了。"),
                k => match k.parse::<usize>() {
                    Ok(k) if (1..=n).contains(&k) => (k - 1, false),
                    _ => bail!("这本书里没有这一章。"),
                },
            };
            set_chapter(b, i, back, &toc);
            let title = toc[i].clone();
            save(st);
            qapp::changed(&toc_addr(&id));
            qapp::go(&reader_addr(&id));
            Ok(Outcome::silent(json!({ "chapter": title }), format!("换到了「{title}」"), Effect::None))
        })
    }
}

struct Delete;
impl Delete {
    /// 要删的那一本。只认书的编号和完整的书名：删了找不回来，不照书名里的几个字猜。
    fn target(st: &State, args: &Value) -> Result<Book> {
        let want = args["book"].as_str().unwrap_or("").trim().trim_matches(['《', '》']).to_string();
        let shelf = &st.saved.shelf;
        match shelf.iter().find(|b| b.id == want).or_else(|| shelf.iter().find(|b| b.title == want)) {
            Some(b) => Ok(b.clone()),
            None => bail!("读书的书架上没有这本书。"),
        }
    }
}
impl Capability for Delete {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "reader.delete",
            "从读书的书架上删除一本书：删除它的文件和读到哪。删了找不回来，要再传一次",
            json!({ "type": "object", "required": ["book"], "properties": {
                "book": { "type": "string", "description": "书的编号，或者完整的书名" }
            } }),
        )
        .risk(Risk::Irreversible)
        .preview("删除《{book}》")
    }
    fn check(&self, args: &Value) -> Result<()> {
        with(|st| Delete::target(st, args).map(|_| ()))
    }
    fn call(&self, args: Value) -> Result<Outcome> {
        with(|st| {
            let book = Delete::target(st, &args)?;
            remove_book(st, &book.id);
            qapp::go("shelf");
            Ok(Outcome::silent(json!({ "book": book.title, "id": book.id }), format!("删除了《{}》", book.title), Effect::None))
        })
    }
}

qapp::main!(|app| {
    app.add(ShelfCap);
    app.add(Open);
    app.add(ChapterCap);
    app.add(Delete);
    app.page("shelf", |_| with(|st| shelf_page(st)));
    app.page("reader", |a| with(|st| reader_page(st, a)));
    app.page("toc", |a| with(|st| toc_page(st, a)));
    app.page("remove", |a| with(|st| remove_page(st, a)));
    // 入口：书架。
    app.entry(|| "shelf".to_string());
    app.on_event(on_event);
    // 起来的时候看一遍：上次没收完的文件接着收。
    with(scan_inbox);
});

#[cfg(test)]
mod tests;
