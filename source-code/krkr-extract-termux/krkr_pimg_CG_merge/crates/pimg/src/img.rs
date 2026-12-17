use crate::psb::Layer;
use anyhow::{anyhow, Context, Result};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};

pub fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let im = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format().map_err(|e| anyhow!("格式识别: {}", e))?
        .decode().map_err(|e| anyhow!("解码: {}", e))?;
    Ok(im.to_rgba8())
}

pub fn ext_of(b: &[u8]) -> &'static str {
    if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" { "webp" }
    else if b.starts_with(b"\x89PNG\r\n\x1a\n") { "png" }
    else if b.starts_with(b"\xff\xd8\xff") { "jpg" }
    else { "bin" }
}

pub fn adjust(im: RgbaImage, l: &Layer) -> RgbaImage {
    let (tw, th) = (l.width, l.height);
    if tw == 0 || th == 0 { return im; }
    let (w, h) = im.dimensions();
    if w == tw && h == th { return im; }
    if w >= tw && h >= th { return image::imageops::crop_imm(&im, 0, 0, tw, th).to_image(); }
    im
}

#[inline]
fn blend(d: Rgba<u8>, s: Rgba<u8>) -> Rgba<u8> {
    let sa = s[3] as u32;
    if sa == 0 { return d; }
    if sa == 255 { return s; }
    let da = d[3] as u32;
    let inv = 255 - sa;
    let oa = sa + (da * inv + 127) / 255;
    if oa == 0 { return Rgba([0, 0, 0, 0]); }
    let ch = |sc: u8, dc: u8| {
        let (sc, dc) = (sc as u32, dc as u32);
        let n = sc * sa + (dc * da * inv + 127) / 255;
        ((n + oa / 2) / oa).min(255) as u8
    };
    Rgba([ch(s[0], d[0]), ch(s[1], d[1]), ch(s[2], d[2]), oa as u8])
}

pub fn put(cv: &mut RgbaImage, src: &RgbaImage, x: i32, y: i32, op: u8) {
    let (cw, ch) = cv.dimensions();
    let (sw, sh) = src.dimensions();
    let x0 = (x as i64).clamp(0, cw as i64) as u32;
    let y0 = (y as i64).clamp(0, ch as i64) as u32;
    let x1 = ((x as i64) + sw as i64).clamp(0, cw as i64) as u32;
    let y1 = ((y as i64) + sh as i64).clamp(0, ch as i64) as u32;
    if x0 >= x1 || y0 >= y1 { return; }
    for dy in y0..y1 {
        let sy = (dy as i64 - y as i64) as u32;
        for dx in x0..x1 {
            let s = *src.get_pixel((dx as i64 - x as i64) as u32, sy);
            if s[3] == 0 { continue; }
            let mut sa = s[3] as u32;
            if op < 255 {
                sa = (sa * op as u32 + 127) / 255;
                if sa == 0 { continue; }
            }
            let d = cv.get_pixel_mut(dx, dy);
            *d = blend(*d, Rgba([s[0], s[1], s[2], sa as u8]));
        }
    }
}

fn quality(c: u8) -> (CompressionType, FilterType) {
    match c {
        0 => (CompressionType::Fast, FilterType::NoFilter),
        1..=2 => (CompressionType::Fast, FilterType::Sub),
        3..=6 => (CompressionType::Default, FilterType::Adaptive),
        _ => (CompressionType::Best, FilterType::Adaptive),
    }
}

pub fn save_png(im: &RgbaImage, path: &Path, c: u8) -> Result<()> {
    if let Some(p) = path.parent() { std::fs::create_dir_all(p)?; }
    let tmp = path.with_extension("tmp");
    {
        let f = std::fs::File::create(&tmp).with_context(|| format!("写 {}", tmp.display()))?;
        let (ct, ft) = quality(c);
        let enc = PngEncoder::new_with_quality(std::io::BufWriter::new(f), ct, ft);
        im.write_with_encoder(enc)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_raw(bytes: &[u8], dir: &Path, stem: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let p = dir.join(format!("{}.{}", stem, ext_of(bytes)));
    std::fs::write(&p, bytes)?;
    Ok(p)
}

const FONT: [[u8; 5]; 10] = [
    [7,5,5,5,7],[2,6,2,2,7],[7,1,7,4,7],[7,1,7,1,7],[5,5,7,1,1],
    [7,4,7,1,7],[7,4,7,5,7],[7,1,2,2,2],[7,5,7,5,7],[7,5,7,1,7],
];

fn num(im: &mut RgbaImage, mut x: u32, y: u32, n: usize, s: u32, col: Rgba<u8>) {
    let ds: Vec<usize> = if n == 0 { vec![0] } else {
        let mut v = Vec::new();
        let mut n = n;
        while n > 0 { v.push(n % 10); n /= 10; }
        v.reverse();
        v
    };
    for d in ds {
        for r in 0..5usize {
            let bits = FONT[d][r];
            for k in 0..3usize {
                if (bits >> (2 - k)) & 1 != 0 {
                    for dy in 0..s {
                        for dx in 0..s {
                            let px = x + k as u32 * s + dx;
                            let py = y + r as u32 * s + dy;
                            if px < im.width() && py < im.height() { im.put_pixel(px, py, col); }
                        }
                    }
                }
            }
        }
        x += 4 * s;
    }
}

pub fn sheet(tiles: &[RgbaImage], cols: u32, tw: u32) -> RgbaImage {
    let th = (tw as f64 * 9.0 / 16.0) as u32;
    let cols = cols.max(1);
    let rows = (tiles.len() as u32 + cols - 1) / cols;
    let mut out = RgbaImage::from_pixel(cols * (tw + 2), rows.max(1) * (th + 2), Rgba([24, 24, 28, 255]));
    for (i, t) in tiles.iter().enumerate() {
        let cx = (i as u32 % cols) * (tw + 2) + 1;
        let cy = (i as u32 / cols) * (th + 2) + 1;
        let small = image::imageops::resize(t, tw, th, image::imageops::FilterType::Triangle);
        image::imageops::overlay(&mut out, &small, cx as i64, cy as i64);
        num(&mut out, cx + 3, cy + 3, i, 3, Rgba([0, 0, 0, 255]));
        num(&mut out, cx + 2, cy + 2, i, 3, Rgba([255, 220, 60, 255]));
    }
    out
}

fn le16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o+1]]) }
fn le32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o+1], b[o+2], b[o+3]]) }
fn le24(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o+1], b[o+2], 0]) }
fn be32(b: &[u8], o: usize) -> u32 { u32::from_be_bytes([b[o], b[o+1], b[o+2], b[o+3]]) }

/// 只读头拿真实尺寸，不解码
pub fn real_size(b: &[u8]) -> (u32, u32) {
    if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        let mut i = 12usize;
        while i + 8 <= b.len() {
            let cc = &b[i..i + 4];
            let cs = le32(b, i + 4) as usize;
            let s = (i + 8).min(b.len());
            let e = (s + cs).min(b.len());
            let bd = &b[s..e];
            if cc == b"VP8X" && bd.len() >= 10 { return (le24(bd, 4) + 1, le24(bd, 7) + 1); }
            if cc == b"VP8 " {
                if let Some(k) = bd.windows(3).position(|w| w == b"\x9d\x01\x2a") {
                    if k + 7 <= bd.len() {
                        return ((le16(bd, k + 3) & 0x3FFF) as u32, (le16(bd, k + 5) & 0x3FFF) as u32);
                    }
                }
                return (0, 0);
            }
            if cc == b"VP8L" && bd.len() >= 5 {
                let v = le32(bd, 1);
                return ((v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1);
            }
            i += 8 + cs + (cs & 1);
        }
        return (0, 0);
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") && b.len() >= 24 { return (be32(b, 16), be32(b, 20)); }
    (0, 0)
}