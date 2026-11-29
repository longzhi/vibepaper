//! 读书的 app 共用的一件事：从 XHTML 或纯文本里取出一段一段的正文。
//! 微信读书（apps/weread）和读书（apps/reader）都用。
//! 这里不分屏：一屏放多少字归系统的长文字控件（qingos 的 ADR 0062 第 16 条）。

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
