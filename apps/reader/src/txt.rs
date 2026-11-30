//! TXT：先猜编码，再分章。网上的 TXT 多半是整本小说一个文件，章名是「第几章 ……」这样的一行。

/// 一章最多多少字。再多就切开：一章是一个文件，开一章要把整章交给长文字的控件。
const MAX_CHAPTER: usize = 12000;

/// 这份字节用什么编码。有 BOM 照 BOM；开头一段是合法的 UTF‑8 就是 UTF‑8；都不是当 GB18030（GBK、GB2312 都在它里面）。
/// 只看开头一段：整本验一遍在设备上太慢。
fn sniff(bytes: &[u8]) -> &'static encoding_rs::Encoding {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc;
    }
    let head = &bytes[..bytes.len().min(64 * 1024)];
    match std::str::from_utf8(head) {
        Ok(_) => encoding_rs::UTF_8,
        // 只是最后一个字被这一段切断了：还是 UTF‑8。
        Err(e) if e.error_len().is_none() && head.len() < bytes.len() => encoding_rs::UTF_8,
        Err(_) => encoding_rs::GB18030,
    }
}

fn is_cn_digit(c: char) -> bool {
    c.is_ascii_digit() || "零〇一二三四五六七八九十百千万两０１２３４５６７８９".contains(c)
}

/// 这一行是不是章名。
#[cfg(test)]
pub fn is_heading(line: &str) -> bool {
    heading_unit(line).is_some()
}

/// 是章名的话，回它是哪一级：'卷'（卷、部、篇、集，下面还有章）或 '章'（别的）。
fn heading_unit(line: &str) -> Option<char> {
    let l = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{3000}');
    let n = l.chars().count();
    if n == 0 || n > 40 {
        return None;
    }
    // 第十二章 / 第 3 回 / 第一卷 ……
    if let Some(rest) = l.strip_prefix('第') {
        let rest = rest.trim_start();
        let digits = rest.chars().take_while(|c| is_cn_digit(*c)).count();
        let mut after = rest.chars().skip(digits).skip_while(|c| c.is_whitespace());
        if let (true, Some(unit)) = (digits > 0, after.next().filter(|c| "章回节卷部篇集幕话".contains(*c))) {
            // 「第一章 风起」「第一章：风起」是章名。「第一章风起」没隔开的也算，
            // 但「第一章的开头，他来了。」是正文：没隔开的不能有句读，也不能太长。
            let split = after.next().is_none_or(|c| c.is_whitespace() || "　：:、.·-—".contains(c));
            if split || (n <= 20 && !l.contains(['，', '。', '！', '？', '；', ',', ';', '!', '?', '“', '”'])) {
                return Some(if "卷部篇集".contains(unit) { '卷' } else { '章' });
            }
        }
        return None;
    }
    // Chapter 12 / CHAPTER IV
    let lower = l.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("chapter ").or_else(|| lower.strip_prefix("part ")) {
        return (rest.chars().next().is_some_and(|c| c.is_ascii_digit() || "ivxlc".contains(c)) && n <= 30).then_some('章');
    }
    // 单独成行的这几个词。
    (n <= 12 && ["楔子", "序章", "序言", "序幕", "前言", "引子", "后记", "尾声", "终章", "番外", "prologue", "epilogue"].iter().any(|w| lower.starts_with(w))).then_some('章')
}

/// 太长的一章切成几块，在段和段之间切。
pub fn split_long(title: &str, paras: Vec<String>, out: &mut Vec<(String, Vec<String>)>) {
    let total: usize = paras.iter().map(|p| p.chars().count()).sum();
    if total <= MAX_CHAPTER {
        out.push((title.to_string(), paras));
        return;
    }
    let pieces = total.div_ceil(MAX_CHAPTER);
    let each = total.div_ceil(pieces);
    let (mut cur, mut used, mut n) = (Vec::new(), 0, 1);
    for p in paras {
        used += p.chars().count();
        cur.push(p);
        if used >= each {
            out.push((format!("{title}（{n}）"), std::mem::take(&mut cur)));
            (used, n) = (0, n + 1);
        }
    }
    if !cur.is_empty() {
        out.push((format!("{title}（{n}）"), cur));
    }
}

/// 一块一块地把 TXT 变成章。整本一次做完在设备上要几十秒，系统等一次调用最多等三十秒，所以分着做。
pub struct Feed {
    decoder: encoding_rs::Decoder,
    /// 解到第几个字节了。
    pub at: usize,
    /// 上一块最后那半行。
    carry: String,
    /// 正在攒的这一章：名字、段、字数、已经切出去几块。
    title: String,
    cur: Vec<String>,
    chars: usize,
    parts: usize,
    /// 攒着的这个名字是不是卷名（下面可能紧跟着章名）。
    volume: bool,
    /// 出过章没有：第一章以前的字叫「开头」，整本没有章名的叫「正文」。
    any_heading: bool,
}

impl Feed {
    /// 不从字节解，直接一段一段喂（[`Feed::line`]）：别的格式里没有目录、没分节的书用它分章。喂完调 [`Feed::end`]。
    pub fn lines() -> Feed {
        Feed::new(&[])
    }

    /// 喂完了：攒着的最后一章交出去。
    pub fn end(&mut self, out: &mut Vec<(String, Vec<String>)>) {
        self.emit(false, out);
    }

    pub fn new(bytes: &[u8]) -> Feed {
        Feed { decoder: sniff(bytes).new_decoder_with_bom_removal(), at: 0, carry: String::new(), title: String::new(), cur: vec![], chars: 0, parts: 0, volume: false, any_heading: false }
    }

    /// 攒着的这一章交出去。`more` 是这一章后面还有（太长，切开的）。
    fn emit(&mut self, more: bool, out: &mut Vec<(String, Vec<String>)>) {
        if self.cur.is_empty() {
            return;
        }
        let base = match (self.title.is_empty(), self.any_heading) {
            (false, _) => self.title.clone(),
            (true, true) => "开头".to_string(),
            (true, false) => "正文".to_string(),
        };
        let title = if more || self.parts > 0 {
            self.parts += 1;
            format!("{base}（{}）", self.parts)
        } else {
            base
        };
        out.push((title, std::mem::take(&mut self.cur)));
        self.chars = 0;
    }

    pub fn line(&mut self, l: &str, out: &mut Vec<(String, Vec<String>)>) {
        let l = l.trim_matches(|c: char| c.is_whitespace() || c == '\u{3000}' || c == '\u{feff}');
        if l.is_empty() {
            return;
        }
        if let Some(unit) = heading_unit(l) {
            if self.cur.is_empty() && !self.title.is_empty() {
                // 两行章名挨着。「第一卷」下面就是「第一章」：合成一个名字。
                // 别的（书开头抄的一列目录）：前一个下面没有字，不要它。
                let merge = self.volume && unit == '章';
                self.title = if merge { format!("{} {l}", self.title) } else { l.to_string() };
                self.volume = !merge && unit == '卷';
            } else {
                // 第一次见到章名时，前面攒的是书的开头。
                self.any_heading = true;
                self.emit(false, out);
                self.title = l.to_string();
                self.parts = 0;
                self.volume = unit == '卷';
            }
            self.any_heading = true;
            return;
        }
        self.chars += l.chars().count();
        self.cur.push(l.to_string());
        // 太长的一章切开，在段和段之间切。
        if self.chars >= MAX_CHAPTER {
            self.emit(true, out);
        }
    }

    /// 再解最多 `max` 个字节，这一块里凑齐的章放进 `out`。回 true 是整本解完了。
    pub fn step(&mut self, bytes: &[u8], max: usize, out: &mut Vec<(String, Vec<String>)>) -> bool {
        let end = (self.at + max).min(bytes.len());
        let last = end == bytes.len();
        let chunk = &bytes[self.at..end];
        let mut text = std::mem::take(&mut self.carry);
        text.reserve(self.decoder.max_utf8_buffer_length(chunk.len()).unwrap_or(chunk.len() * 3));
        let (_, read, _) = self.decoder.decode_to_string(chunk, &mut text, last);
        self.at += read;
        // 最后一行可能只到了一半：留到下一块。
        let whole = if last { text.len() } else { text.rfind('\n').map(|i| i + 1).unwrap_or(0) };
        for l in text[..whole].lines() {
            self.line(l, out);
        }
        self.carry = text[whole..].to_string();
        if last && self.at >= bytes.len() {
            self.emit(false, out);
            return true;
        }
        false
    }
}

/// 一本 TXT 一口气分成章（测试用）。
#[cfg(test)]
pub fn chapters(bytes: &[u8]) -> Vec<(String, Vec<String>)> {
    let mut feed = Feed::new(bytes);
    let mut out = Vec::new();
    while !feed.step(bytes, 64 * 1024, &mut out) {}
    out
}
