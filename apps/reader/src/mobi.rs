//! MOBI 和 AZW3：Kindle 的两种书。外壳是同一个（Palm 的数据库文件：一串「记录」），里面不一样：
//! - MOBI（老的，版本号不到 8）：正文是一整份 HTML。分章看分页的标记 `<mbp:pagebreak>` 和目录指到的位置。
//! - AZW3（新的，版本号 8，也叫 KF8）：正文是很多个文件。每个文件存成一副骨架加几块内容，
//!   骨架表和碎块表说每一块插在骨架的哪里。
//! - 一个 `.mobi` 里可以两份都有：前半是老的，后半是新的。两份都有时读新的。
//!
//! 正文的压缩有三种：不压、PalmDOC、Huffman（亚马逊自己出的书多半是这种）。三种都认。
//! 带锁（DRM）的不认。
//!
//! 收书是一步一步做的（系统等 app 的一次调用最多 30 秒）：先一步解一些记录，全解开以后一步交几节。

use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

const NONE: usize = 0xFFFF_FFFF;
/// 老的 MOBI 里没分章的一大段，切成这么大的块交出去。
const CHUNK: usize = 200_000;

fn u16be(b: &[u8], at: usize) -> Result<usize> {
    let s = b.get(at..at + 2).ok_or_else(|| anyhow!("文件不全"))?;
    Ok(u16::from_be_bytes([s[0], s[1]]) as usize)
}

fn u32be(b: &[u8], at: usize) -> Result<usize> {
    let s = b.get(at..at + 4).ok_or_else(|| anyhow!("文件不全"))?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// 外壳：一串记录。
struct Pdb<'a> {
    bytes: &'a [u8],
    offs: Vec<usize>,
}

impl<'a> Pdb<'a> {
    fn open(bytes: &'a [u8]) -> Result<Pdb<'a>> {
        if bytes.get(60..68) != Some(b"BOOKMOBI") {
            bail!("不是 MOBI 也不是 AZW3");
        }
        let n = u16be(bytes, 76)?;
        let mut offs = Vec::with_capacity(n + 1);
        for i in 0..n {
            offs.push(u32be(bytes, 78 + 8 * i)?);
        }
        offs.push(bytes.len());
        Ok(Pdb { bytes, offs })
    }

    fn rec(&self, i: usize) -> Result<&'a [u8]> {
        let (a, b) = (*self.offs.get(i).ok_or_else(|| anyhow!("没有第 {i} 条记录"))?, self.offs[i + 1]);
        self.bytes.get(a..b).ok_or_else(|| anyhow!("第 {i} 条记录不全"))
    }

    fn len(&self) -> usize {
        self.offs.len() - 1
    }
}

/// 一份书的头（一个文件里可以有两份）。记录的号都已经加上了这份书从第几条记录开始。
#[derive(Clone)]
struct Header {
    base: usize,
    comp: usize,
    text_recs: usize,
    locked: bool,
    version: usize,
    utf8: bool,
    /// 每条正文记录后面跟着哪几种多余的字节。
    extra: usize,
    huff: (usize, usize),
    ncx: usize,
    frag: usize,
    skel: usize,
    fdst: usize,
    title: String,
    author: String,
    /// 新的那一份从第几条记录开始（EXTH 的 121）。
    boundary: usize,
}

fn header(pdb: &Pdb, base: usize) -> Result<Header> {
    let r = pdb.rec(base)?;
    if r.get(16..20) != Some(b"MOBI") {
        bail!("不是 MOBI 也不是 AZW3");
    }
    let hlen = u32be(r, 20)?;
    let version = u32be(r, 36)?;
    let utf8 = u32be(r, 28)? == 65001;
    // 头短的老文件里没有后面这些。
    let field = |at: usize| if hlen + 16 >= at + 4 { u32be(r, at).unwrap_or(NONE) } else { NONE };
    let rel = |v: usize| if v == NONE { NONE } else { v + base };
    let decode = |b: &[u8]| -> String {
        if utf8 {
            String::from_utf8_lossy(b).into_owned()
        } else {
            encoding_rs::WINDOWS_1252.decode(b).0.into_owned()
        }
    };
    let mut h = Header {
        base,
        comp: u16be(r, 0)?,
        text_recs: u16be(r, 8)?,
        locked: u16be(r, 12)? != 0,
        version,
        utf8,
        extra: if hlen >= 0xE4 && version >= 5 { u16be(r, 242).unwrap_or(0) } else { 0 },
        huff: (rel(field(112)), field(116)),
        ncx: rel(field(244)),
        frag: if version >= 8 { rel(field(248)) } else { NONE },
        skel: if version >= 8 { rel(field(252)) } else { NONE },
        fdst: if version >= 8 { rel(field(192)) } else { NONE },
        title: String::new(),
        author: String::new(),
        boundary: NONE,
    };
    if let (Ok(at), Ok(n)) = (u32be(r, 84), u32be(r, 88)) {
        if let Some(name) = r.get(at..at + n) {
            h.title = decode(name);
        }
    }
    // EXTH：书名、作者这些。
    if field(128) != NONE && field(128) & 0x40 != 0 && r.get(16 + hlen..20 + hlen) == Some(b"EXTH") {
        let mut at = 16 + hlen + 12;
        for _ in 0..u32be(r, 16 + hlen + 8)? {
            let (Ok(kind), Ok(len)) = (u32be(r, at), u32be(r, at + 4)) else { break };
            let Some(data) = r.get(at + 8..at + len) else { break };
            match kind {
                100 if h.author.is_empty() => h.author = decode(data),
                503 => h.title = decode(data),
                121 if data.len() == 4 => h.boundary = u32be(data, 0)?,
                _ => {}
            }
            if len < 8 {
                break;
            }
            at += len;
        }
    }
    Ok(h)
}

// ───────────────────────── 解压 ─────────────────────────

/// 一条正文记录后面多余的字节有多少。
fn trailing(rec: &[u8], flags: usize) -> usize {
    let mut num = 0;
    let mut f = flags >> 1;
    while f != 0 {
        if f & 1 != 0 {
            // 长度写在最后，倒着读：一个字节 7 位，最高位是 1 的那个字节是头。
            let (mut size, mut bit, mut v) = (rec.len().saturating_sub(num), 0, 0usize);
            while size > 0 {
                let b = rec[size - 1] as usize;
                v |= (b & 0x7f) << bit;
                bit += 7;
                size -= 1;
                if b & 0x80 != 0 || bit >= 28 {
                    break;
                }
            }
            num += v;
        }
        f >>= 1;
    }
    if flags & 1 != 0 && num < rec.len() {
        num += (rec[rec.len() - num - 1] as usize & 3) + 1;
    }
    num.min(rec.len())
}

fn palmdoc(data: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        i += 1;
        match c {
            1..=8 => {
                let end = (i + c as usize).min(data.len());
                out.extend_from_slice(&data[i..end]);
                i = end;
            }
            0x80..=0xbf => {
                let Some(&c2) = data.get(i) else { break };
                i += 1;
                let v = (((c as usize) << 8) | c2 as usize) & 0x3fff;
                let (dist, len) = (v >> 3, (v & 7) + 3);
                if dist == 0 || dist > out.len() - start {
                    continue;
                }
                for _ in 0..len {
                    out.push(out[out.len() - dist]);
                }
            }
            0xc0..=0xff => {
                out.push(b' ');
                out.push(c ^ 0x80);
            }
            _ => out.push(c),
        }
    }
}

/// Huffman 的表：一条记录是码表（HUFF），后面几条是词典（CDIC）。词典里的词自己也可以是压着的，用到才解。
struct Huff {
    /// 码的头 8 位 → （码长，是不是到头了，这个码长最大的码）。
    dict1: Vec<(usize, bool, u64)>,
    mincode: [u64; 33],
    maxcode: [u64; 33],
    words: Vec<(Vec<u8>, bool)>,
}

impl Huff {
    fn load(pdb: &Pdb, first: usize, count: usize) -> Result<Huff> {
        let h = pdb.rec(first)?;
        if h.get(0..4) != Some(b"HUFF") {
            bail!("这本书的压缩表是坏的");
        }
        let (off1, off2) = (u32be(h, 8)?, u32be(h, 12)?);
        let mut dict1 = Vec::with_capacity(256);
        for i in 0..256 {
            let v = u32be(h, off1 + 4 * i)? as u64;
            let len = (v & 0x1f) as usize;
            if len == 0 {
                bail!("这本书的压缩表是坏的");
            }
            dict1.push((len, v & 0x80 != 0, (((v >> 8) + 1) << (32 - len)) - 1));
        }
        let (mut mincode, mut maxcode) = ([0u64; 33], [0u64; 33]);
        maxcode[0] = (1u64 << 32) - 1;
        for len in 1..=32 {
            mincode[len] = (u32be(h, off2 + 8 * (len - 1))? as u64) << (32 - len);
            maxcode[len] = ((u32be(h, off2 + 8 * (len - 1) + 4)? as u64 + 1) << (32 - len)) - 1;
        }
        let mut words = Vec::new();
        for i in 1..count {
            let c = pdb.rec(first + i)?;
            if c.get(0..4) != Some(b"CDIC") {
                bail!("这本书的压缩词典是坏的");
            }
            let (phrases, bits) = (u32be(c, 8)?, u32be(c, 12)?);
            let n = (1usize << bits.min(24)).min(phrases.saturating_sub(words.len()));
            for k in 0..n {
                let off = u16be(c, 16 + 2 * k)?;
                let blen = u16be(c, 16 + off)?;
                let word = c.get(18 + off..18 + off + (blen & 0x7fff)).ok_or_else(|| anyhow!("这本书的压缩词典是坏的"))?;
                words.push((word.to_vec(), blen & 0x8000 != 0));
            }
        }
        Ok(Huff { dict1, mincode, maxcode, words })
    }

    fn unpack(&mut self, data: &[u8], depth: u32, out: &mut Vec<u8>) -> Result<()> {
        if depth > 32 {
            bail!("这本书的压缩词典绕成了圈");
        }
        let word = |pos: usize| (0..8).fold(0u64, |x, i| (x << 8) | *data.get(pos + i).unwrap_or(&0) as u64);
        let mut left = data.len() as i64 * 8;
        let (mut pos, mut x, mut n) = (0usize, word(0), 32i32);
        loop {
            if n <= 0 {
                pos += 4;
                x = word(pos);
                n += 32;
            }
            let code = (x >> n) & 0xFFFF_FFFF;
            let (mut len, term, mut max) = self.dict1[(code >> 24) as usize];
            if !term {
                while len < 32 && code < self.mincode[len] {
                    len += 1;
                }
                max = self.maxcode[len];
            }
            n -= len as i32;
            left -= len as i64;
            if left < 0 {
                return Ok(());
            }
            let r = (max.wrapping_sub(code) >> (32 - len)) as usize;
            let entry = self.words.get_mut(r).ok_or_else(|| anyhow!("这本书的正文解不开"))?;
            if !entry.1 {
                let packed = std::mem::take(&mut entry.0);
                let mut plain = Vec::new();
                self.unpack(&packed, depth + 1, &mut plain)?;
                self.words[r] = (plain, true);
            }
            out.extend_from_slice(&self.words[r].0);
        }
    }
}

// ───────────────────────── 索引表 ─────────────────────────

/// 索引表的一行：名字，和几个带编号的数。
struct Row {
    ident: Vec<u8>,
    tags: BTreeMap<u8, Vec<usize>>,
}

impl Row {
    fn tag(&self, tag: u8, i: usize) -> Option<usize> {
        self.tags.get(&tag)?.get(i).copied()
    }
}

/// 不定长的数：一个字节 7 位，最高位是 1 的是最后一个字节。回（数，用了几个字节）。
fn varint(b: &[u8], at: usize) -> (usize, usize) {
    let (mut v, mut n) = (0usize, 0);
    while let Some(&c) = b.get(at + n) {
        v = (v << 7) | (c & 0x7f) as usize;
        n += 1;
        if c & 0x80 != 0 || n >= 5 {
            break;
        }
    }
    (v, n.max(1))
}

/// 读一张索引表：每一行，和它带的字符串（目录里的章名在这里面）。
fn index<'a>(pdb: &Pdb<'a>, first: usize) -> Result<(Vec<Row>, Vec<&'a [u8]>)> {
    let h = pdb.rec(first)?;
    if h.get(0..4) != Some(b"INDX") {
        bail!("索引表不对");
    }
    let (hlen, count, strings) = (u32be(h, 4)?, u32be(h, 24)?, u32be(h, 52)?);
    if h.get(hlen..hlen + 4) != Some(b"TAGX") {
        bail!("索引表不对");
    }
    let (tagx_len, control_bytes) = (u32be(h, hlen + 4)?, u32be(h, hlen + 8)?);
    // 每一项：编号、一个值占几个数、掩码、是不是一个控制字节的结尾。
    let table: Vec<[u8; 4]> = h
        .get(hlen + 12..hlen + tagx_len)
        .ok_or_else(|| anyhow!("索引表不对"))?
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    let mut rows = Vec::new();
    for i in 1..=count {
        let d = pdb.rec(first + i)?;
        if d.get(0..4) != Some(b"INDX") {
            bail!("索引表不对");
        }
        let (idxt, n) = (u32be(d, 20)?, u32be(d, 24)?);
        for k in 0..n {
            let start = u16be(d, idxt + 4 + 2 * k)?;
            let end = if k + 1 < n { u16be(d, idxt + 4 + 2 * (k + 1))? } else { idxt };
            let e = d.get(start..end).ok_or_else(|| anyhow!("索引表不对"))?;
            let Some(&ilen) = e.first() else { continue };
            let ident = e.get(1..1 + ilen as usize).ok_or_else(|| anyhow!("索引表不对"))?.to_vec();
            let ctl = 1 + ilen as usize;
            let mut at = ctl + control_bytes;
            // 先照控制字节看每个编号有几个值，或者占几个字节。
            let mut plan: Vec<(u8, Option<usize>, Option<usize>, usize)> = Vec::new();
            let mut ci = 0;
            for &[tag, per, mask, end_flag] in &table {
                if end_flag == 1 {
                    ci += 1;
                    continue;
                }
                let v = e.get(ctl + ci).copied().unwrap_or(0) & mask;
                if v == 0 {
                    continue;
                }
                if v == mask && mask.count_ones() > 1 {
                    let (bytes, used) = varint(e, at);
                    at += used;
                    plan.push((tag, None, Some(bytes), per as usize));
                } else {
                    plan.push((tag, Some((v >> mask.trailing_zeros()) as usize), None, per as usize));
                }
            }
            let mut tags = BTreeMap::new();
            for (tag, values, bytes, per) in plan {
                let mut out = Vec::new();
                if let Some(values) = values {
                    for _ in 0..values * per {
                        let (v, used) = varint(e, at);
                        at += used;
                        out.push(v);
                    }
                } else {
                    let stop = at + bytes.unwrap_or(0);
                    while at < stop {
                        let (v, used) = varint(e, at);
                        at += used;
                        out.push(v);
                    }
                }
                tags.insert(tag, out);
            }
            rows.push(Row { ident, tags });
        }
    }
    let mut text = Vec::new();
    for i in 0..strings {
        text.push(pdb.rec(first + count + 1 + i)?);
    }
    Ok((rows, text))
}

/// 索引表带的字符串里的一条。
fn label(text: &[&[u8]], off: usize) -> String {
    let Some(rec) = text.get(off >> 16) else { return String::new() };
    let (len, used) = varint(rec, off & 0xffff);
    let at = (off & 0xffff) + used;
    // 名字里可以有 &#30446; 这样的写法。
    rec.get(at..at + len).map(|b| pagetext::paragraphs(&String::from_utf8_lossy(b)).join(" ")).unwrap_or_default()
}

// ───────────────────────── 分节 ─────────────────────────

/// 一节：目录里的名字，和它的字节在解开的正文里的哪几段。
/// 每一段是（插在这一节已经拼好的部分的哪里，从正文的哪里起，多长）。
struct Part {
    name: String,
    /// 是上一节切下来的后半截，接在上一章后面。
    more: bool,
    pieces: Vec<(usize, usize, usize)>,
    /// 这一节拼好以后，目录指到它中间的哪几处（从小到大）：从那里起是另一章，名字是什么。
    cuts: Vec<(usize, String)>,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// 标签里 `key=` 后面的数：`filepos=0000123`、`filepos="123"` 都认。
fn number_after(tag: &[u8], key: &[u8]) -> Option<usize> {
    let at = find(tag, key, 0)? + key.len();
    let digits: String = tag[at..].iter().skip_while(|c| **c == b'"' || **c == b'\'').take_while(|c| c.is_ascii_digit()).map(|c| *c as char).collect();
    digits.parse().ok()
}

/// 老的 MOBI：分页的标记和目录指到的位置都是一节的开头。
fn old_parts(pdb: &Pdb, h: &Header, raw: &[u8]) -> (Vec<Part>, bool) {
    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    // 目录：索引表里有就用它。
    if h.ncx != NONE {
        if let Ok((rows, text)) = index(pdb, h.ncx) {
            for r in &rows {
                if let (Some(pos), Some(off)) = (r.tag(1, 0), r.tag(3, 0)) {
                    let name = label(&text, off);
                    if pos < raw.len() && !name.is_empty() {
                        names.entry(pos).or_insert(name);
                    }
                }
            }
        }
    }
    let mut breaks = Vec::new();
    let mut at = 0;
    while let Some(i) = find(raw, b"<mbp:pagebreak", at) {
        breaks.push(i);
        at = i + 1;
    }
    // 没有索引表：书里自己排的目录页。开头的 <guide> 里写着它在哪，它里面每个链接指到一章的开头。
    if names.is_empty() {
        let head = &raw[..raw.len().min(8192)];
        let mut at = 0;
        let mut toc = None;
        while let Some(i) = find(head, b"<reference", at) {
            let end = find(head, b">", i).unwrap_or(head.len());
            let tag = &head[i..end];
            if find(tag, b"\"toc\"", 0).is_some() || find(tag, b"=toc", 0).is_some() {
                toc = number_after(tag, b"filepos=");
            }
            at = i + 1;
        }
        if let Some(start) = toc.filter(|p| *p < raw.len()) {
            let end = breaks.iter().copied().find(|b| *b > start).unwrap_or(raw.len());
            let page = &raw[start..end];
            let mut at = 0;
            while let Some(i) = find(page, b"<a ", at) {
                let Some(gt) = find(page, b">", i) else { break };
                let close = find(page, b"</a>", gt).unwrap_or(gt + 1);
                if let Some(pos) = number_after(&page[i..gt], b"filepos=") {
                    let name = pagetext::paragraphs(&decode(h, &page[gt + 1..close])).join(" ");
                    if pos < raw.len() && !name.trim().is_empty() {
                        names.entry(pos).or_insert(name.trim().to_string());
                    }
                }
                at = gt;
            }
        }
    }
    let mut cuts: Vec<usize> = breaks.iter().copied().chain(names.keys().copied()).chain([0, raw.len()]).collect();
    cuts.sort();
    cuts.dedup();
    let mut parts = Vec::new();
    for w in cuts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut name = names.get(&a).cloned().unwrap_or_default();
        // 没分章的一大段切成几块，在一个段落的开头切。
        loop {
            let cut = if b - a > CHUNK + CHUNK / 4 {
                [&b"<p"[..], b"<div", b"<br"].iter().filter_map(|t| find(&raw[..b], t, a + CHUNK)).min().unwrap_or(b)
            } else {
                b
            };
            parts.push(Part { more: name.is_empty() && a != w[0], name: std::mem::take(&mut name), pieces: vec![(0, a, cut - a)], cuts: vec![] });
            if cut >= b {
                break;
            }
            a = cut;
        }
    }
    (parts, !names.is_empty())
}

/// AZW3：骨架表一行是一个文件，碎块表说每一块插在哪。目录指到碎块表的行。
fn new_parts(pdb: &Pdb, h: &Header, raw: &[u8]) -> Result<(Vec<Part>, bool)> {
    // 正文后面还跟着样式表这些，表里第一段才是正文。
    let mut end = raw.len();
    if h.fdst != NONE {
        if let Ok(f) = pdb.rec(h.fdst) {
            if f.get(0..4) == Some(b"FDST") {
                end = u32be(f, 16).unwrap_or(end).min(end);
            }
        }
    }
    if h.skel == NONE || h.frag == NONE {
        return Ok((vec![Part { name: String::new(), more: false, pieces: vec![(0, 0, end)], cuts: vec![] }], false));
    }
    let (skels, _) = index(pdb, h.skel)?;
    let (frags, _) = index(pdb, h.frag)?;
    // 目录：每一条指到（碎块表的第几行，那一块里的第几个字节）。碎块表的那一行说这一块插在整本的哪里，
    // 两个加起来是这一章在整本里的位置。几章可以在同一个文件里。
    let mut marks: BTreeMap<usize, String> = BTreeMap::new();
    if h.ncx != NONE {
        if let Ok((rows, text)) = index(pdb, h.ncx) {
            for r in &rows {
                let at = r.tag(6, 0).and_then(|row| frags.get(row)).and_then(|f| String::from_utf8_lossy(&f.ident).trim().parse::<usize>().ok());
                if let (Some(at), Some(off)) = (at, r.tag(3, 0)) {
                    let name = label(&text, off);
                    if !name.is_empty() {
                        marks.entry(at + r.tag(6, 1).unwrap_or(0)).or_insert(name);
                    }
                }
            }
        }
    }
    let mut parts = Vec::new();
    let mut next = 0;
    for s in &skels {
        let (Some(n), Some(pos), Some(len)) = (s.tag(1, 0), s.tag(6, 0), s.tag(6, 1)) else { bail!("骨架表不对") };
        let mut pieces = vec![(0, pos, len)];
        let mut at = pos + len;
        for f in frags.iter().skip(next).take(n) {
            let insert: usize = String::from_utf8_lossy(&f.ident).trim().parse().map_err(|_| anyhow!("碎块表不对"))?;
            let flen = f.tag(6, 1).ok_or_else(|| anyhow!("碎块表不对"))?;
            pieces.push((insert.saturating_sub(pos), at, flen));
            at += flen;
        }
        next += n;
        if at > end {
            bail!("正文比表里写的短");
        }
        // 这个文件在整本里从 pos 到 at。
        let cuts = marks.range(pos..at).map(|(p, name)| (p - pos, name.clone())).collect();
        parts.push(Part { name: String::new(), more: false, pieces, cuts });
    }
    Ok((parts, !marks.is_empty()))
}

fn decode(h: &Header, bytes: &[u8]) -> String {
    if h.utf8 {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned()
    }
}

// ───────────────────────── 一步一步收 ─────────────────────────

/// 交出去的一节。
pub struct Section {
    /// 目录里的名字。没有是空的。
    pub name: String,
    /// 是上一节的后半截：不管有没有目录，都接在上一章后面。
    pub more: bool,
    pub paras: Vec<String>,
}

pub struct Feed {
    pub title: String,
    pub author: String,
    h: Header,
    huff: Option<Huff>,
    /// 解开的正文，和下一条要解的记录（从 1 数）。
    raw: Vec<u8>,
    next_rec: usize,
    /// 正文全解开以后才有。
    parts: Option<Vec<Part>>,
    next_part: usize,
    toc: bool,
    flat: bool,
}

impl Feed {
    pub fn new(bytes: &[u8]) -> Result<Feed> {
        Self::pick(bytes, false)
    }

    /// `old`：两份都有时读老的那份（只有测试用）。
    pub fn pick(bytes: &[u8], old: bool) -> Result<Feed> {
        let pdb = Pdb::open(bytes)?;
        let mut h = header(&pdb, 0)?;
        let (title, author) = (h.title.clone(), h.author.clone());
        // 两份都有：新的那份前面有一条写着 BOUNDARY 的记录。
        if h.version < 8 && !old && h.boundary != NONE && h.boundary > 0 && h.boundary < pdb.len() && pdb.rec(h.boundary - 1)?.starts_with(b"BOUNDARY") {
            if let Ok(k) = header(&pdb, h.boundary) {
                if k.version >= 8 {
                    h = k;
                }
            }
        }
        if h.locked {
            bail!("这本书有锁（DRM）");
        }
        let huff = match h.comp {
            1 | 2 => None,
            0x4448 => Some(Huff::load(&pdb, h.huff.0, h.huff.1)?),
            other => bail!("不认识这本书的压缩方式（{other}）"),
        };
        let pick = |a: &str, b: &str| if a.trim().is_empty() { b.trim().to_string() } else { a.trim().to_string() };
        Ok(Feed { title: pick(&h.title, &title), author: pick(&h.author, &author), h, huff, raw: Vec::new(), next_rec: 1, parts: None, next_part: 0, toc: false, flat: false })
    }

    /// 这本书有没有目录。有的话，目录里没名字的节是上一章的后半截。全解开以后才知道。
    pub fn has_toc(&self) -> bool {
        self.toc
    }

    /// 这本书没有目录，正文也没分成几节（整本是一两大块）。这时照「第几章」这样的行来分章。全解开以后才知道。
    pub fn flat(&self) -> bool {
        self.flat
    }

    /// 做一步，大约 `max` 字节的正文。回 true 是做完了。`bytes` 是整个文件，每一步都给同一份。
    pub fn step(&mut self, bytes: &[u8], max: usize, out: &mut Vec<Section>) -> Result<bool> {
        let pdb = Pdb::open(bytes)?;
        if self.parts.is_none() {
            let start = self.raw.len();
            while self.next_rec <= self.h.text_recs && self.raw.len() - start < max {
                let rec = pdb.rec(self.h.base + self.next_rec)?;
                let rec = &rec[..rec.len() - trailing(rec, self.h.extra)];
                match &mut self.huff {
                    Some(huff) => huff.unpack(rec, 0, &mut self.raw)?,
                    None if self.h.comp == 2 => palmdoc(rec, &mut self.raw),
                    None => self.raw.extend_from_slice(rec),
                }
                self.next_rec += 1;
            }
            if self.next_rec <= self.h.text_recs {
                return Ok(false);
            }
            self.huff = None;
            let (parts, toc) = if self.h.version >= 8 { new_parts(&pdb, &self.h, &self.raw)? } else { old_parts(&pdb, &self.h, &self.raw) };
            self.flat = !toc && parts.iter().filter(|p| !p.more).count() <= 2;
            self.parts = Some(parts);
            self.toc = toc;
            return Ok(false);
        }
        let parts = self.parts.as_ref().expect("上面刚看过");
        let mut budget = max as isize;
        while self.next_part < parts.len() && budget > 0 {
            let p = &parts[self.next_part];
            self.next_part += 1;
            let mut file: Vec<u8> = Vec::new();
            for &(insert, from, len) in &p.pieces {
                let piece = self.raw.get(from..from + len).ok_or_else(|| anyhow!("正文比表里写的短"))?;
                let at = insert.min(file.len());
                file.splice(at..at, piece.iter().copied());
            }
            budget -= file.len() as isize + 2000;
            // 目录指到这一节中间的，从那里切开。
            let mut from = 0;
            let mut name = p.name.clone();
            for (cut, next) in p.cuts.iter().map(|(c, n)| ((*c).min(file.len()), n.clone())).chain([(file.len(), String::new())]) {
                let paras = pagetext::paragraphs(&decode(&self.h, &file[from..cut.max(from)]));
                if !paras.is_empty() {
                    out.push(Section { name: std::mem::take(&mut name), more: p.more, paras });
                }
                (from, name) = (cut.max(from), next);
            }
        }
        Ok(self.next_part >= parts.len())
    }
}

// ───────────────────────── 给测试做书 ─────────────────────────

#[cfg(test)]
pub mod make {
    //! 给测试做 MOBI 和 AZW3。只做到这个文件读得出来的程度。

    fn be16(v: usize) -> [u8; 2] {
        (v as u16).to_be_bytes()
    }
    fn be32(v: usize) -> [u8; 4] {
        (v as u32).to_be_bytes()
    }

    /// 外壳：把记录排好。
    pub fn pdb(recs: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0u8; 78];
        out[60..68].copy_from_slice(b"BOOKMOBI");
        out[76..78].copy_from_slice(&be16(recs.len()));
        let mut at = 78 + 8 * recs.len() + 2;
        for r in recs {
            out.extend_from_slice(&be32(at));
            out.extend_from_slice(&[0; 4]);
            at += r.len();
        }
        out.extend_from_slice(&[0, 0]);
        for r in recs {
            out.extend_from_slice(r);
        }
        out
    }

    /// PalmDOC 的压法里最笨的一种：不找重复，只把不能直接写的字节包起来。
    pub fn palmdoc(text: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for &c in text {
            if c == 0 || (9..=0x7f).contains(&c) {
                out.push(c);
            } else {
                out.extend_from_slice(&[1, c]);
            }
        }
        out
    }

    pub struct Spec<'a> {
        pub title: &'a str,
        pub author: &'a str,
        pub version: usize,
        /// 1 不压，2 PalmDOC，0x4448 Huffman。
        pub comp: usize,
        pub locked: bool,
        pub text: &'a [u8],
        /// 目录、碎块表、骨架表：每张是几条记录。没有的给空的。
        pub ncx: Vec<Vec<u8>>,
        pub frag: Vec<Vec<u8>>,
        pub skel: Vec<Vec<u8>>,
        /// 文件后半还有一份新的：它从第几条记录开始。
        pub boundary: Option<usize>,
    }

    /// 一份书的全部记录：头、正文、几张表。记录号从 0 数（放在文件后半时由读的那边加上去）。
    pub fn book(s: Spec) -> Vec<Vec<u8>> {
        // 正文 4096 字节一条。每条后面带一个字节的尾巴（多字节字符那一种，标志的第 0 位）。
        let chunks: Vec<&[u8]> = s.text.chunks(4096).collect();
        let mut recs: Vec<Vec<u8>> = Vec::new();
        let mut text_recs = Vec::new();
        for c in &chunks {
            let mut r = match s.comp {
                2 => palmdoc(c),
                0x4448 => c.iter().map(|b| 255 - b).collect(),
                _ => c.to_vec(),
            };
            r.push(0);
            text_recs.push(r);
        }
        let mut at = 1 + text_recs.len();
        let mut place = |t: &Vec<Vec<u8>>| {
            if t.is_empty() {
                return 0xFFFF_FFFF;
            }
            let i = at;
            at += t.len();
            i
        };
        let (ncx, frag, skel) = (place(&s.ncx), place(&s.frag), place(&s.skel));
        let huff = if s.comp == 0x4448 { at } else { 0xFFFF_FFFF };
        let hlen = 264;
        let mut h = vec![0u8; 16 + hlen];
        h[0..2].copy_from_slice(&be16(s.comp));
        h[4..8].copy_from_slice(&be32(s.text.len()));
        h[8..10].copy_from_slice(&be16(chunks.len()));
        h[10..12].copy_from_slice(&be16(4096));
        h[12..14].copy_from_slice(&be16(if s.locked { 2 } else { 0 }));
        h[16..20].copy_from_slice(b"MOBI");
        h[20..24].copy_from_slice(&be32(hlen));
        h[28..32].copy_from_slice(&be32(65001));
        h[36..40].copy_from_slice(&be32(s.version));
        h[112..116].copy_from_slice(&be32(huff));
        h[116..120].copy_from_slice(&be32(2));
        h[128..132].copy_from_slice(&be32(0x40));
        h[192..196].copy_from_slice(&be32(0xFFFF_FFFF));
        h[242..244].copy_from_slice(&be16(1));
        h[244..248].copy_from_slice(&be32(ncx));
        h[248..252].copy_from_slice(&be32(frag));
        h[252..256].copy_from_slice(&be32(skel));
        let mut exth = Vec::new();
        let boundary = be32(s.boundary.unwrap_or(0xFFFF_FFFF));
        for (kind, data) in [(100, s.author.as_bytes()), (503, s.title.as_bytes()), (121, &boundary[..])] {
            exth.extend_from_slice(&be32(kind));
            exth.extend_from_slice(&be32(8 + data.len()));
            exth.extend_from_slice(data);
        }
        h.extend_from_slice(b"EXTH");
        h.extend_from_slice(&be32(12 + exth.len()));
        h.extend_from_slice(&be32(3));
        h.extend_from_slice(&exth);
        recs.push(h);
        recs.extend(text_recs);
        recs.extend(s.ncx);
        recs.extend(s.frag);
        recs.extend(s.skel);
        if s.comp == 0x4448 {
            // 最简单的 Huffman 表：每个码都是 8 位，码 c 是词典里的第 255-c 个词，第 i 个词是字节 i。
            // 上面把正文的每个字节 b 写成了 255-b，解出来正好是 b。
            let mut hf = b"HUFF\0\0\0\x18".to_vec();
            hf.extend_from_slice(&be32(24));
            hf.extend_from_slice(&be32(24 + 1024));
            hf.extend_from_slice(&[0; 8]);
            for _ in 0..256 {
                hf.extend_from_slice(&be32((255 << 8) | 0x80 | 8));
            }
            hf.extend_from_slice(&[0; 256]);
            let mut cd = b"CDIC\0\0\0\x10".to_vec();
            cd.extend_from_slice(&be32(256));
            cd.extend_from_slice(&be32(8));
            for i in 0..256 {
                cd.extend_from_slice(&be16(512 + 3 * i));
            }
            for i in 0..256 {
                cd.extend_from_slice(&be16(0x8001));
                cd.push(i as u8);
            }
            recs.push(hf);
            recs.push(cd);
        }
        recs
    }

    fn varint(mut v: usize) -> Vec<u8> {
        let mut out = vec![(v & 0x7f) as u8 | 0x80];
        v >>= 7;
        while v > 0 {
            out.insert(0, (v & 0x7f) as u8);
            v >>= 7;
        }
        out
    }

    /// 一张索引表。`tags` 是每个编号一个值占几个数；`rows` 是每一行的名字和每个编号的值（照 `tags` 的顺序，每行都全）。
    /// `strings` 是它带的字符串那一条记录。回这张表的几条记录。
    pub fn index(tags: &[(u8, u8)], rows: &[(String, Vec<Vec<usize>>)], strings: Option<Vec<u8>>) -> Vec<Vec<u8>> {
        let mut head = vec![0u8; 192];
        head[0..4].copy_from_slice(b"INDX");
        head[4..8].copy_from_slice(&be32(192));
        head[24..28].copy_from_slice(&be32(1));
        head[52..56].copy_from_slice(&be32(strings.is_some() as usize));
        head.extend_from_slice(b"TAGX");
        head.extend_from_slice(&be32(12 + 4 * (tags.len() + 1)));
        head.extend_from_slice(&be32(1));
        for (i, (tag, per)) in tags.iter().enumerate() {
            head.extend_from_slice(&[*tag, *per, 1 << i, 0]);
        }
        head.extend_from_slice(&[0, 0, 0, 1]);
        let mut data = vec![0u8; 192];
        let mut offs = Vec::new();
        for (ident, values) in rows {
            offs.push(data.len());
            data.push(ident.len() as u8);
            data.extend_from_slice(ident.as_bytes());
            data.push((1u16 << tags.len()) as u8 - 1);
            for v in values.iter().flatten() {
                data.extend(varint(*v));
            }
        }
        let idxt = data.len();
        data.extend_from_slice(b"IDXT");
        for o in offs {
            data.extend_from_slice(&be16(o));
        }
        data[0..4].copy_from_slice(b"INDX");
        data[4..8].copy_from_slice(&be32(192));
        data[20..24].copy_from_slice(&be32(idxt));
        data[24..28].copy_from_slice(&be32(rows.len()));
        let mut out = vec![head, data];
        out.extend(strings);
        out
    }

    /// 索引表带的字符串：几条名字。回（那条记录，每条名字在里面的位置）。
    pub fn strings(names: &[&str]) -> (Vec<u8>, Vec<usize>) {
        let (mut rec, mut offs) = (Vec::new(), Vec::new());
        for n in names {
            offs.push(rec.len());
            rec.extend(varint(n.len()));
            rec.extend_from_slice(n.as_bytes());
        }
        (rec, offs)
    }
}
