// src/psb.rs — PSB (M2/E-mote) 字符串表提取，从 psb_all.rs 精简移植

use std::fs;
use std::io::Write;
use std::path::Path;

fn u(d: &[u8], p: usize, n: usize) -> usize {
    let mut v = 0usize;
    for i in 0..n {
        v |= (d[p + i] as usize) << (8 * i);
    }
    v
}

fn read_table(d: &[u8], mut p: usize, end: usize) -> Result<(Vec<usize>, usize), String> {
    if p >= end {
        return Err("table out of range".to_string());
    }
    let cw = d[p];
    p += 1;
    let n = match cw {
        0x0d => 1,
        0x0e => 2,
        0x0f => 3,
        0x10 => 4,
        _ => return Err(format!("bad count code: 0x{:02x}", cw)),
    };
    if p + n > d.len() {
        return Err("table out of range".to_string());
    }
    let count = u(d, p, n);
    p += n;
    if count > 500000 {
        return Err("table too large".to_string());
    }
    if p >= end {
        return Err("missing entry width".to_string());
    }
    let ew = d[p];
    p += 1;
    let width = ew as i32 - 0x0c;
    if count == 0 {
        return Ok((Vec::new(), p));
    }
    if width <= 0 || width > 4 {
        return Err(format!("bad entry width: 0x{:02x}", ew));
    }
    let width = width as usize;
    if p + count * width > end {
        return Err("table too long".to_string());
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        entries.push(u(d, p + i * width, width));
    }
    Ok((entries, p + count * width))
}

fn try_string_table(d: &[u8], tab: usize, data: usize, h: &[usize; 8]) -> Option<Vec<String>> {
    if !(0 < tab && tab < data && data <= d.len()) {
        return None;
    }
    let (offs, base) = read_table(d, tab, data).ok()?;
    if base != data {
        return None;
    }
    if offs.is_empty() || offs[0] != 0 {
        return None;
    }
    let mut end = d.len();
    for &x in h.iter() {
        if x > data && x < end {
            end = x;
        }
    }
    let size = end - data;
    for &off in offs.iter() {
        if off > size {
            return None;
        }
    }
    let mut out = Vec::with_capacity(offs.len());
    for &off in offs.iter() {
        let p = data + off;
        if p >= end {
            out.push(String::new());
            continue;
        }
        let mut e = p;
        while e < end && d[e] != 0 {
            e += 1;
        }
        out.push(String::from_utf8_lossy(&d[p..e]).into_owned());
    }
    Some(out)
}

/// 读取 PSB 文件，返回所有字符串（按字符串表顺序）。
pub fn extract_strings(path: &Path) -> Result<Vec<String>, String> {
    let d = fs::read(path).map_err(|e| e.to_string())?;
    if d.len() < 4 || &d[..4] != &b"PSB\0"[..] {
        return Err("not PSB".to_string());
    }
    if d.len() < 40 {
        return Err("header too short".to_string());
    }
    let mut h = [0usize; 8];
    for i in 0..8 {
        h[i] = u(&d, 8 + i * 4, 4);
    }
    // v2 布局：h[2] = 偏移表，h[3] = 字符串数据区
    let mut candidates: Vec<(usize, usize)> = vec![(h[2], h[3])];
    for &tab in h.iter() {
        for &data in h.iter() {
            if 0 < tab && tab < data && data <= d.len() {
                let pair = (tab, data);
                if !candidates.contains(&pair) {
                    candidates.push(pair);
                }
            }
        }
    }
    for &(tab, data) in candidates.iter() {
        if let Some(strings) = try_string_table(&d, tab, data, &h) {
            return Ok(strings);
        }
    }
    Err("string table not found".to_string())
}

/// ky02_1.txt.scn → ky02_1.txt；a.scn → a.txt；其他 → 原名.txt
pub fn default_out_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let low = name.to_lowercase();
    if low.ends_with(".txt.scn") {
        return format!("{}.txt", &name[..name.len() - 8]);
    }
    if low.ends_with(".scn") {
        return format!("{}.txt", &name[..name.len() - 4]);
    }
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => &name[..],
    };
    format!("{}.txt", stem)
}

/// 按 psb_all 默认行为写文件：跳过空字符串，每个字符串一行。
pub fn write_strings_to(strings: &[String], path: &Path) -> std::io::Result<()> {
    let mut content = String::new();
    for s in strings {
        if s.is_empty() {
            continue;
        }
        content.push_str(s);
        content.push('\n');
    }
    let mut f = fs::File::create(path)?;
    f.write_all(content.as_bytes())
}