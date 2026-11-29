//! 够读 EPUB 的 zip：找到目录，按名字取一个文件。只认不压缩（0）和 deflate（8），不认加密和 zip64。

use anyhow::{anyhow, bail, Result};

struct Entry {
    name: String,
    method: u16,
    packed: usize,
    size: usize,
    /// 本地文件头在哪。
    at: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
}

/// 解开以后一个文件最大多少。书里的一章到不了这么大；比这大的多半是坏文件。
const MAX_ENTRY: usize = 32 << 20;

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Zip<'a>> {
        let bad = || anyhow!("不是 zip，或者文件不完整");
        // 目录的结尾在文件最后：22 个字节，后面可能有一段注释。
        let from = bytes.len().saturating_sub(22 + 65535);
        let end = (from..bytes.len().saturating_sub(21))
            .rev()
            .find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
            .ok_or_else(bad)?;
        let count = u16_at(bytes, end + 10).ok_or_else(bad)?;
        let mut at = u32_at(bytes, end + 16).ok_or_else(bad)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if bytes.get(at..at + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
                return Err(bad());
            }
            let flags = u16_at(bytes, at + 8).ok_or_else(bad)?;
            let method = u16_at(bytes, at + 10).ok_or_else(bad)? as u16;
            let packed = u32_at(bytes, at + 20).ok_or_else(bad)?;
            let size = u32_at(bytes, at + 24).ok_or_else(bad)?;
            let (n, m, k) = (
                u16_at(bytes, at + 28).ok_or_else(bad)?,
                u16_at(bytes, at + 30).ok_or_else(bad)?,
                u16_at(bytes, at + 32).ok_or_else(bad)?,
            );
            let local = u32_at(bytes, at + 42).ok_or_else(bad)?;
            let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + n).ok_or_else(bad)?).into_owned();
            if flags & 1 != 0 {
                bail!("这个文件加了密码，读不了");
            }
            entries.push(Entry { name, method, packed, size, at: local });
            at += 46 + n + m + k;
        }
        Ok(Zip { bytes, entries })
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.name == name)
    }

    /// 取一个文件。名字先照原样找，找不到再不分大小写找一遍（有的书目录里写的和包里的差一个大小写）。
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let e = self
            .entries
            .iter()
            .find(|e| e.name == name)
            .or_else(|| self.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)))
            .ok_or_else(|| anyhow!("书里没有 {name}"))?;
        let bad = || anyhow!("书里的 {name} 是坏的");
        let b = self.bytes;
        if b.get(e.at..e.at + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err(bad());
        }
        let start = e.at + 30 + u16_at(b, e.at + 26).ok_or_else(bad)? + u16_at(b, e.at + 28).ok_or_else(bad)?;
        let data = b.get(start..start + e.packed).ok_or_else(bad)?;
        if e.size > MAX_ENTRY {
            bail!("书里的 {name} 太大了");
        }
        match e.method {
            0 => Ok(data.to_vec()),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, e.size.max(1)).map_err(|_| bad()),
            m => bail!("书里的 {name} 用了不认识的压缩方式（{m}）"),
        }
    }
}

/// 给测试做一个 zip。`deflate` 是压不压。
#[cfg(test)]
pub fn make(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (name, data) in files {
        let at = out.len() as u32;
        let packed = if deflate { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
        let head = |sig: &[u8]| {
            let mut h = sig.to_vec();
            h.extend_from_slice(&[0, 0, if deflate { 8 } else { 0 }, 0]); // 标志、方式
            h.extend_from_slice(&[0; 8]); // 时间、日期、CRC（这里不查）
            h.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&[0, 0]); // 附加段长
            h
        };
        out.extend(head(&[0x50, 0x4b, 0x03, 0x04, 20, 0]));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        dir.extend(head(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0]));
        dir.extend_from_slice(&[0; 10]); // 注释长、盘号、两个属性
        dir.extend_from_slice(&at.to_le_bytes());
        dir.extend_from_slice(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend_from_slice(&dir);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}
