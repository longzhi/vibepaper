//! EPUB：一个 zip，里面是一章一个 XHTML，加上说顺序和目录的几个 XML。
//! 这里只要字：图、样式、字体都不看。XML 不用正经的解析器：书里的 XML 常常不规矩，这里只找要的那几个标签。

use crate::zip::Zip;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

/// XML 里的一个标签。
struct Tag<'a> {
    /// 不带名字空间前缀的名字，小写。
    name: String,
    end: bool,
    attrs: Vec<(String, String)>,
    /// 标签在原文里从哪到哪。
    from: usize,
    to: usize,
    src: &'a str,
}

impl Tag<'_> {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// 把 XML 切成标签。注释、声明、CDATA 跳过。
fn tags(xml: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(lt) = xml[i..].find('<').map(|p| p + i) {
        let rest = &xml[lt..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map(|p| lt + p + 3).unwrap_or(xml.len());
            continue;
        }
        let Some(gt) = rest.find('>').map(|p| lt + p) else { break };
        i = gt + 1;
        let inner = xml[lt + 1..gt].trim_end_matches('/').trim();
        if inner.starts_with(['!', '?']) {
            continue;
        }
        let end = inner.starts_with('/');
        let inner = inner.trim_start_matches('/');
        let (full, mut rest) = inner.split_at(inner.find(char::is_whitespace).unwrap_or(inner.len()));
        let name = full.rsplit(':').next().unwrap_or(full).to_ascii_lowercase();
        let mut attrs = Vec::new();
        while let Some(eq) = rest.find('=') {
            let key = rest[..eq].trim();
            let key = key.rsplit(char::is_whitespace).next().unwrap_or(key).to_ascii_lowercase();
            let v = rest[eq + 1..].trim_start();
            let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
            let Some(close) = v[1..].find(q) else { break };
            attrs.push((key, unescape(&v[1..1 + close])));
            rest = &v[close + 2..];
        }
        out.push(Tag { name, end, attrs, from: lt, to: gt + 1, src: xml });
    }
    out
}

/// 第 i 个标签到它的结束标签之间的字（里面的标签去掉）。
fn text_of(tags: &[Tag], i: usize) -> String {
    let t = &tags[i];
    let close = tags[i + 1..].iter().find(|c| c.end && c.name == t.name);
    let inner = &t.src[t.to..close.map(|c| c.from).unwrap_or(t.to)];
    pagetext::paragraphs(inner).join(" ")
}

/// %XX 换回字节。书里的链接常常把中文和空格写成这样。
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `base` 这个文件里写的链接 `href`，在包里是哪个文件。`#` 后面的不要。
fn resolve(base: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(""));
    let mut parts: Vec<&str> = if href.starts_with('/') { vec![] } else { base.split('/').collect() };
    parts.pop();
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

pub struct Epub<'a> {
    zip: Zip<'a>,
    pub title: String,
    pub author: String,
    /// 照读的顺序：包里的文件名。
    spine: Vec<String>,
    /// 目录里给这个文件起的名字。
    names: BTreeMap<String, String>,
}

impl<'a> Epub<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Epub<'a>> {
        let zip = Zip::open(bytes)?;
        let text = |name: &str| -> Result<String> { Ok(String::from_utf8_lossy(&zip.read(name)?).into_owned()) };
        let container = text("META-INF/container.xml").map_err(|_| anyhow!("不是 EPUB：里面没有 META-INF/container.xml"))?;
        let opf_path = tags(&container)
            .iter()
            .find(|t| t.name == "rootfile")
            .and_then(|t| t.attr("full-path").map(percent_decode))
            .ok_or_else(|| anyhow!("EPUB 里没写内容在哪"))?;
        let opf = text(&opf_path)?;
        let ts = tags(&opf);
        let first = |name: &str| ts.iter().position(|t| !t.end && t.name == name).map(|i| text_of(&ts, i)).unwrap_or_default();
        let (title, author) = (first("title"), first("creator"));
        // 清单：id → 文件。
        let mut items: BTreeMap<&str, (String, &str, &str)> = BTreeMap::new();
        for t in ts.iter().filter(|t| !t.end && t.name == "item") {
            if let (Some(id), Some(href)) = (t.attr("id"), t.attr("href")) {
                items.insert(id, (resolve(&opf_path, href), t.attr("media-type").unwrap_or(""), t.attr("properties").unwrap_or("")));
            }
        }
        let spine: Vec<String> = ts
            .iter()
            .filter(|t| !t.end && t.name == "itemref")
            .filter_map(|t| items.get(t.attr("idref")?).map(|i| i.0.clone()))
            .collect();
        if spine.is_empty() {
            bail!("EPUB 里没有正文的顺序");
        }
        // 目录：EPUB 3 是一个 XHTML（properties 里有 nav），EPUB 2 是 NCX。两个都看，先到的算。
        let mut names = BTreeMap::new();
        let nav = items.values().find(|i| i.2.split_whitespace().any(|p| p == "nav")).map(|i| i.0.clone());
        let ncx = ts
            .iter()
            .find(|t| !t.end && t.name == "spine")
            .and_then(|t| items.get(t.attr("toc")?))
            .or_else(|| items.values().find(|i| i.1 == "application/x-dtbncx+xml"))
            .map(|i| i.0.clone());
        if let Some(path) = &nav {
            if let Ok(x) = text(path) {
                let ts = tags(&x);
                for (i, t) in ts.iter().enumerate().filter(|(_, t)| !t.end && t.name == "a") {
                    if let Some(href) = t.attr("href") {
                        let label = text_of(&ts, i);
                        if !label.is_empty() {
                            names.entry(resolve(path, href)).or_insert(label);
                        }
                    }
                }
            }
        }
        if let Some(path) = &ncx {
            if let Ok(x) = text(path) {
                let ts = tags(&x);
                let mut label = String::new();
                for (i, t) in ts.iter().enumerate().filter(|(_, t)| !t.end) {
                    match t.name.as_str() {
                        "text" => label = text_of(&ts, i),
                        "content" => {
                            if let (Some(src), false) = (t.attr("src"), label.is_empty()) {
                                names.entry(resolve(path, src)).or_insert(std::mem::take(&mut label));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(Epub { zip, title, author, spine, names })
    }

    /// 正文一共几个文件。不是每个都有字（封面、版权页可能是一张图）。
    pub fn len(&self) -> usize {
        self.spine.len()
    }

    /// 第 i 个文件：目录里的名字（没有是空的）和一段一段的字。
    pub fn section(&self, i: usize) -> Result<(String, Vec<String>)> {
        let path = self.spine.get(i).ok_or_else(|| anyhow!("没有这一节"))?;
        let body = String::from_utf8_lossy(&self.zip.read(path)?).into_owned();
        Ok((self.names.get(path).cloned().unwrap_or_default(), pagetext::paragraphs(&body)))
    }

    /// 这本书有没有目录。有的话，目录里没名字的文件是上一章的后半截。
    pub fn has_toc(&self) -> bool {
        !self.names.is_empty()
    }

    /// 出版社加了锁（DRM）的书：正文是加密的，解出来是乱的。
    pub fn locked(&self) -> bool {
        self.zip.has("META-INF/encryption.xml") && (self.zip.has("META-INF/rights.xml") || self.zip.has("META-INF/sinf.xml"))
    }
}
