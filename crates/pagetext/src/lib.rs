//! 读书的 app 共用的两件事：从 XHTML 或纯文本里取出一段一段的正文，把一章分成页。
//! 微信读书（apps/weread）和读书（apps/reader）都用。屏和字号归系统，app 量不了：一页放多少字是人调的两个数。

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
