//! 二维码画成一张 PNG，给登录页的图用。这里自己编一个最小的：一位黑白，不压缩。

use anyhow::{anyhow, Result};

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// 一位黑白的 PNG。`dark(x, y)` 说这个点是不是黑的。
pub fn png_1bit(w: usize, h: usize, dark: impl Fn(usize, usize) -> bool) -> Vec<u8> {
    let stride = w.div_ceil(8);
    let mut raw = Vec::with_capacity((stride + 1) * h);
    for y in 0..h {
        raw.push(0); // 这一行不做预测
        let mut row = vec![0xffu8; stride];
        for x in 0..w {
            if dark(x, y) {
                row[x / 8] &= !(0x80 >> (x % 8));
            }
        }
        raw.extend_from_slice(&row);
    }
    // zlib：不压缩的块，一块最多 65535 字节。
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(b) = blocks.next() {
        z.push(if blocks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[1, 0, 0, 0, 0]); // 一位、灰度
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// 二维码的点阵：边长和每个点黑不黑。
pub fn matrix(text: &str) -> Result<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| anyhow!("二维码编不出来：{e:?}"))?;
    let n = code.width();
    Ok((
        n,
        code.to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect(),
    ))
}

/// 二维码的图。`scale` 是一个点画几个像素。`aspect` 是宽是高的几倍，码在正中间；登录页用 1（方的）。
pub fn png(text: &str, scale: usize, aspect: usize) -> Result<Vec<u8>> {
    let (n, dots) = matrix(text)?;
    let quiet = 4;
    let side = (n + quiet * 2) * scale;
    let (w, h) = (side * aspect.max(1), side);
    let left = (w - side) / 2;
    Ok(png_1bit(w, h, |x, y| {
        if x < left || x >= left + side {
            return false;
        }
        let (mx, my) = ((x - left) / scale, y / scale);
        if mx < quiet || my < quiet || mx >= n + quiet || my >= n + quiet {
            return false;
        }
        dots[(my - quiet) * n + (mx - quiet)]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_has_valid_structure() {
        let p = png(
            "https://weread.qq.com/web/confirm?pf=2&uid=0123456789abcdef0123456789abcdef",
            6,
            3,
        )
        .unwrap();
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        let w = u32::from_be_bytes(p[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(p[20..24].try_into().unwrap());
        assert_eq!(w, h * 3);
        assert!(h >= 6 * (21 + 8));
        // 每一块的 CRC 都对。
        let mut i = 8;
        let mut kinds = Vec::new();
        while i < p.len() {
            let len = u32::from_be_bytes(p[i..i + 4].try_into().unwrap()) as usize;
            let crc = u32::from_be_bytes(p[i + 8 + len..i + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&p[i + 4..i + 8 + len]));
            kinds.push(String::from_utf8_lossy(&p[i + 4..i + 8]).into_owned());
            i += 12 + len;
        }
        assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
    }

    /// 码画出来真的扫得出原来的字：用一个二维码识别库读回来。
    #[test]
    fn the_code_scans_back() {
        let text = "https://weread.qq.com/web/confirm?uid=0f8fad5b-d9cb-469f-a165-70867728950e";
        let (n, dots) = matrix(text).unwrap();
        let (scale, quiet) = (6usize, 4usize);
        let side = (n + quiet * 2) * scale;
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| {
            let (mx, my) = (x / scale, y / scale);
            let dark = mx >= quiet
                && my >= quiet
                && mx < n + quiet
                && my < n + quiet
                && dots[(my - quiet) * n + (mx - quiet)];
            if dark {
                0
            } else {
                255
            }
        });
        let grids = img.detect_grids();
        assert_eq!(grids.len(), 1);
        assert_eq!(grids[0].decode().unwrap().1, text);
    }

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }
}
