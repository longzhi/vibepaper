//! 微信读书网页版的几个算法：编号的散列、请求的签名、章节正文的解码、XHTML 取字。
//! 这些都跟着腾讯的前端走，前端一改这里就要改，所以放在一个文件里。
//! 出处在 docs/weread.md。

use sha2::{Digest, Sha256};

pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

fn md5_hex(s: &str) -> String {
    format!("{:x}", md5::compute(s.as_bytes()))
}

/// 阅读页地址和请求里的编号：书的编号、章的编号、时间戳都过这一道。
pub fn e(value: &str) -> String {
    let h = md5_hex(value);
    let mut out = h[..3].to_string();
    let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    let chunks: Vec<String> = if digits {
        value
            .as_bytes()
            .chunks(9)
            .map(|c| {
                format!(
                    "{:x}",
                    std::str::from_utf8(c)
                        .unwrap_or("0")
                        .parse::<u64>()
                        .unwrap_or(0)
                )
            })
            .collect()
    } else {
        vec![value.bytes().map(|b| format!("{b:x}")).collect()]
    };
    out.push(if digits { '3' } else { '4' });
    out.push('2');
    out.push_str(&h[30..32]);
    for (i, c) in chunks.iter().enumerate() {
        out.push_str(&format!("{:02x}", c.len()));
        out.push_str(c);
        if i + 1 < chunks.len() {
            out.push('g');
        }
    }
    if out.len() < 20 {
        let need = 20 - out.len();
        out.push_str(&h[..need]);
    }
    let tail = md5_hex(&out);
    out.push_str(&tail[..3]);
    out
}

/// JavaScript 的 encodeURIComponent。
pub fn uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 请求体的字段按名字排好，拼成一行。`s` 不算。值已经是字符串：数字照写，布尔写 true、false。
pub fn sorted_query(fields: &[(&str, String)]) -> String {
    let mut f: Vec<&(&str, String)> = fields.iter().filter(|(k, _)| *k != "s").collect();
    f.sort_by(|a, b| a.0.cmp(b.0));
    f.iter()
        .map(|(k, v)| format!("{k}={}", uri(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// 请求的签名。
pub fn sign(q: &str) -> String {
    let c = q.as_bytes();
    let n = c.len();
    let (mut a, mut b) = (0x1505_1505u32, 0x1505_1505u32);
    let mut i = n as i64 - 1;
    while i > 0 {
        let iu = i as usize;
        a = 0x7fff_ffff & (a ^ (c[iu] as u32).wrapping_shl(((n - iu) % 30) as u32));
        b = 0x7fff_ffff & (b ^ (c[iu - 1] as u32).wrapping_shl((iu % 30) as u32));
        i -= 2;
    }
    format!("{:x}", a as u64 + b as u64)
}

/// 上报进度用的 appId：从 User-Agent 算。
pub fn app_id(ua: &str) -> String {
    let prefix: String = ua
        .split(' ')
        .take(12)
        .map(|p| (p.len() % 10).to_string())
        .collect();
    let mut hash: u32 = 0;
    for ch in ua.encode_utf16() {
        hash = (hash.wrapping_mul(131).wrapping_add(ch as u32)) & 0x7fff_ffff;
    }
    format!("wb{prefix}h{hash}")
}

/// 计时上报的那个校验：sha256(ts + rn + token)。
pub fn sg(ts: i64, rn: u32, token: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("{ts}{rn}{token}").as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 一段分片：前 32 个字符是后面那截的 MD5（大写）。对得上才要。
pub fn shard_body(shard: &str) -> Option<&str> {
    if shard.len() < 32 || !shard.is_char_boundary(32) {
        return None;
    }
    let (head, body) = shard.split_at(32);
    if !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (md5_hex(body).eq_ignore_ascii_case(head)).then_some(body)
}

/// 要交换的位置，从尾巴上的几个字符算。
fn swaps(v: &[u8]) -> Vec<usize> {
    let n = v.len();
    if n < 4 {
        return vec![];
    }
    if n < 11 {
        return vec![0, 2];
    }
    let k = 4.min(n.div_ceil(10));
    let mut seed = String::new();
    for i in (n - k..n).rev() {
        // 字符的二进制写法，当成四进制的数读。
        let bin = format!("{:b}", v[i]);
        let val = bin.bytes().fold(0u64, |acc, d| acc * 4 + (d - b'0') as u64);
        seed.push_str(&val.to_string());
    }
    let m = n - k - 2;
    let w = m.to_string().len();
    let mut out = Vec::new();
    let mut i = 0;
    while out.len() < 10 && i + w < seed.len() {
        out.push(seed[i..i + w].parse::<usize>().unwrap_or(0) % m);
        out.push(seed[i + 1..i + 1 + w].parse::<usize>().unwrap_or(0) % m);
        i += w;
    }
    out
}

fn base64_any(s: &[u8]) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s {
        if c == b'=' || c == b'\n' || c == b'\r' {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// 几段分片（已经去掉 MD5 头）接起来，解成正文。
pub fn decode_joined(joined: &str) -> Option<String> {
    if joined.len() < 2 {
        return None;
    }
    let mut v: Vec<u8> = joined.as_bytes()[1..].to_vec();
    let sw = swaps(&v);
    let mut i = sw.len();
    while i >= 2 {
        i -= 1; // i 指向一对里的后一个
        for shift in [1usize, 0] {
            let (x, y) = (sw[i] + shift, sw[i - 1] + shift);
            if x < v.len() && y < v.len() {
                v.swap(x, y);
            }
        }
        i -= 1;
    }
    String::from_utf8(base64_any(&v)?).ok()
}

/// 几段分片解成正文。有一段的 MD5 对不上就不要。
pub fn decode_shards(shards: &[&str]) -> Option<String> {
    let mut joined = String::new();
    for s in shards {
        joined.push_str(shard_body(s.trim())?);
    }
    decode_joined(&joined)
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "nbsp" | "ensp" | "emsp" => ' ',
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            return char::from_u32(code);
        }
    })
}

/// 正文里的段：XHTML 去掉标签，或者纯文本按行分。空段不要。
pub fn paragraphs(body: &str) -> Vec<String> {
    let mut text = String::with_capacity(body.len());
    if body.contains('<') && body.contains('>') {
        let mut rest = body;
        // head、style、script 里的不是正文。
        let mut skip_until: Option<&str> = None;
        while let Some(lt) = rest.find('<') {
            if skip_until.is_none() {
                text.push_str(&rest[..lt]);
            }
            let Some(gt) = rest[lt..].find('>') else {
                break;
            };
            let tag = rest[lt + 1..lt + gt].trim().to_ascii_lowercase();
            rest = &rest[lt + gt + 1..];
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if let Some(end) = skip_until {
                if tag.starts_with('/') && name == end {
                    skip_until = None;
                }
                continue;
            }
            match name.as_str() {
                "head" | "style" | "script" if !tag.starts_with('/') && !tag.ends_with('/') => {
                    skip_until = Some(match name.as_str() {
                        "head" => "head",
                        "style" => "style",
                        _ => "script",
                    })
                }
                "p" | "div" | "br" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "tr"
                | "blockquote" | "section" | "title" => text.push('\n'),
                _ => {}
            }
        }
        if skip_until.is_none() {
            text.push_str(rest);
        }
    } else {
        text.push_str(body);
    }
    // 实体。
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        match tail
            .find(';')
            .filter(|&semi| semi <= 10)
            .and_then(|semi| entity(&tail[..semi]).map(|c| (c, semi)))
        {
            Some((c, semi)) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out.lines()
        .map(|l| {
            l.trim_matches(|c: char| c.is_whitespace() || c == '\u{3000}')
                .to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

/// 一个字在屏上占几分宽：汉字 2，英文和数字 1。
fn width(c: char) -> usize {
    if (c as u32) < 0x2e80 {
        1
    } else {
        2
    }
}

/// 一段占几行。`cols` 是一行能放几个汉字。段首空两个字。
fn lines_of(p: &str, cols: usize) -> usize {
    let units: usize = p.chars().map(width).sum::<usize>() + 4;
    units.div_ceil(cols * 2).max(1)
}

/// 把一章分成页。一页是几段；太长的段从中间切开。返回每页的段，和每页第一个字在这章里是第几个字。
pub fn paginate(paras: &[String], cols: usize, rows: usize) -> Vec<(usize, Vec<String>)> {
    let (cols, rows) = (cols.max(4), rows.max(2));
    let mut pages: Vec<(usize, Vec<String>)> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let (mut used, mut offset, mut start) = (0usize, 0usize, 0usize);
    for p in paras {
        let mut rest: &str = p;
        loop {
            let need = lines_of(rest, cols);
            // 段之间空半行，这里按一段多算一行的一半：两段算一行。
            let gap = if cur.is_empty() { 0 } else { 1 };
            if used + need + gap <= rows {
                used += need + gap;
                offset += rest.chars().count();
                cur.push(rest.to_string());
                break;
            }
            let room = rows.saturating_sub(used + gap);
            if room >= 2 {
                // 这一页还放得下几行：切一截放这里。
                let budget = room * cols * 2 - 4;
                let mut units = 0;
                let mut cut = rest.len();
                for (i, c) in rest.char_indices() {
                    units += width(c);
                    if units > budget {
                        cut = i;
                        break;
                    }
                }
                let (head, tail) = rest.split_at(cut);
                if !head.is_empty() {
                    offset += head.chars().count();
                    cur.push(head.to_string());
                }
                rest = tail;
            }
            pages.push((start, std::mem::take(&mut cur)));
            start = offset;
            used = 0;
            if rest.is_empty() {
                break;
            }
        }
    }
    if !cur.is_empty() {
        pages.push((start, cur));
    }
    if pages.is_empty() {
        pages.push((0, vec![]));
    }
    pages
}

#[cfg(test)]
/// 照解码反着做一遍，给测试用。
pub(crate) fn encode(text: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut v = Vec::new();
    for c in text.as_bytes().chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        v.push(T[(n >> 18) as usize & 63]);
        v.push(T[(n >> 12) as usize & 63]);
        if c.len() > 1 {
            v.push(T[(n >> 6) as usize & 63]);
        }
        if c.len() > 2 {
            v.push(T[n as usize & 63]);
        }
    }
    let sw = swaps(&v);
    let mut i = 1;
    while i < sw.len() {
        for shift in [0usize, 1] {
            v.swap(sw[i] + shift, sw[i - 1] + shift);
        }
        i += 2;
    }
    let body = format!("x{}", String::from_utf8(v).unwrap());
    format!("{}{}", md5_hex(&body).to_uppercase(), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e_matches_known_values() {
        assert_eq!(e("43208843"), "c9c321c07293508bc9c79df");
        assert_eq!(e("2"), "c81322c012c81e728d9d180");
        assert_eq!(e("119"), "07e323f027707e1cd7dc674");
    }

    #[test]
    fn query_is_sorted_and_encoded() {
        let q = sorted_query(&[
            ("c", "x y".into()),
            ("b", "1".into()),
            ("s", "zz".into()),
            ("a", "中".into()),
        ]);
        assert_eq!(q, "a=%E4%B8%AD&b=1&c=x%20y");
    }

    #[test]
    fn sign_is_stable() {
        // 自己照算法手算过一遍的小例子：长度 2，只走一轮。
        // a = 0x15051505 ^ ('b' << 1)，b = 0x15051505 ^ ('a' << 1)。
        let a = 0x1505_1505u32 ^ ((b'b' as u32) << 1);
        let b = 0x1505_1505u32 ^ ((b'a' as u32) << 1);
        assert_eq!(sign("ab"), format!("{:x}", a as u64 + b as u64));
        assert_eq!(sign(""), format!("{:x}", 0x1505_1505u64 * 2));
    }

    #[test]
    fn shards_decode_back() {
        let text =
            "<html><body><p>第一段，有中文。</p><p>Second paragraph &amp; more.</p></body></html>"
                .repeat(7);
        let whole = encode(&text);
        assert_eq!(decode_shards(&[&whole]).as_deref(), Some(text.as_str()));
        // MD5 对不上的不要。
        let mut bad = whole.clone();
        bad.push('A');
        assert_eq!(decode_shards(&[&bad]), None);
        for short in ["ab", "abcdef", "一二三四五"] {
            assert_eq!(decode_shards(&[&encode(short)]).as_deref(), Some(short));
        }
    }

    #[test]
    fn xhtml_becomes_paragraphs() {
        let x = "<html><head><title>t</title><style>p{color:red}</style></head><body><h1>第一章</h1><p>　　他说：&ldquo;好。&rdquo;</p><p>a&nbsp;b &#20013;&#x6587; R&D</p><div><img src=\"x\"/></div></body></html>";
        assert_eq!(paragraphs(x), ["第一章", "他说：“好。”", "a b 中文 R&D"]);
        assert_eq!(
            paragraphs("第一行\r\n\u{3000}\u{3000}第二行\r\n\r\n"),
            ["第一行", "第二行"]
        );
    }

    #[test]
    fn pages_keep_every_character() {
        let paras: Vec<String> = vec!["短的一段。".into(), "长".repeat(500), "尾巴。".into()];
        let pages = paginate(&paras, 20, 10);
        assert!(pages.len() >= 3);
        let all: String = pages
            .iter()
            .flat_map(|(_, ps)| ps.iter().map(String::as_str))
            .collect();
        assert_eq!(all, paras.concat());
        // 每页开头的位置对得上前面的字数。
        let mut seen = 0;
        for (start, ps) in &pages {
            assert_eq!(*start, seen);
            seen += ps.iter().map(|p| p.chars().count()).sum::<usize>();
        }
        assert_eq!(paginate(&[], 20, 10).len(), 1);
    }
}

#[cfg(test)]
mod probe {
    /// 调真数据用：WR_PROBE=<前缀> 时读 <前缀>.e_0、.e_1、.e_3，只报解没解出来、几段。平时不跑。
    #[test]
    fn decode_saved_shards() {
        let Ok(p) = std::env::var("WR_PROBE") else { return };
        let parts: Vec<String> = ["e_0", "e_1", "e_3"].iter().map(|n| std::fs::read_to_string(format!("{p}.{n}")).unwrap()).collect();
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        let body = super::decode_shards(&refs);
        eprintln!("PROBE decoded={} paras={:?}", body.is_some(), body.as_deref().map(|b| super::paragraphs(b).len()));
        if let Ok(h) = std::env::var("WR_PROBE_HTML") {
            let html = std::fs::read_to_string(h).unwrap();
            let at = html.find("id=\"js_content\"").unwrap();
            let rest = &html[at..];
            let rest = &rest[rest.find('>').unwrap() + 1..];
            let ps = super::paragraphs(&rest[..rest.find("<script").unwrap_or(rest.len())]);
            eprintln!("PROBE mp paras={} chars={} longest={}", ps.len(), ps.iter().map(|p| p.chars().count()).sum::<usize>(), ps.iter().map(|p| p.chars().count()).max().unwrap_or(0));
        }
    }
}
