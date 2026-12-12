// psb_all.rs — PSB (M2 / E-mote) 字符串表导出工具（Rust 移植版，零依赖）
//
// 与 Python 版行为对齐：
//   默认逐文件输出「原名称.txt」：ky02_1.txt.scn -> ky02_1.txt
//   支持: psb_all '*'   （引号内通配符由程序自行展开，支持 ** 递归）
//
// Termux 构建（二选一）：
//   pkg install rust
//   rustc -O src/main.rs -o psb_all        # 零依赖，无需 cargo / 联网拉 crate
//   cargo build --release                  # 产物在 target/release/psb_all
//
// 兼容 rustc 1.41+（edition 2018），Termux 当前工具链直接可用。

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::process;

const HELP: &str = "\
usage: psb_all [-h] [-o OUTPUT] [--outdir OUTDIR] [--stdout] [--index] [--jp]
               [--keep-empty] [--escape-newlines]
               paths [paths ...]

PSB 字符串表导出，默认输出 原名称.txt

positional arguments:
  paths                 文件或通配符，例如 * 或 *.txt.scn

optional arguments:
  -h, --help            show this help message and exit
  -o OUTPUT, --output OUTPUT
                        仅单文件时指定输出名；默认原名称.txt
  --outdir OUTDIR       输出目录，默认当前目录
  --stdout              输出到终端/管道，不写文件
  --index               每行前加字符串索引
  --jp                  只输出含日文/中文的字符串
  --keep-empty          保留空字符串
  --escape-newlines     把字符串内部换行写成 \\n，减少物理换行
";

// ---------------- 参数 ----------------

pub struct Args {
    pub paths: Vec<String>,
    pub output: Option<String>,
    pub outdir: String,
    pub stdout_mode: bool,
    pub index: bool,
    pub jp: bool,
    pub keep_empty: bool,
    pub escape_newlines: bool,
}

impl Args {
    fn new() -> Args {
        Args {
            paths: Vec::new(),
            output: None,
            outdir: ".".to_string(),
            stdout_mode: false,
            index: false,
            jp: false,
            keep_empty: false,
            escape_newlines: false,
        }
    }
}

pub enum ParseOutcome {
    Ok(Args),
    Help,
    Error(String),
}

fn split_eq(s: &str) -> (&str, Option<String>) {
    match s.find('=') {
        Some(k) => (&s[..k], Some(s[k + 1..].to_string())),
        None => (s, None),
    }
}

fn flag_no_val(s: &str, attached: &Option<String>) -> Result<(), String> {
    if attached.is_some() {
        return Err(format!("argument {}: ignored explicit argument", s));
    }
    Ok(())
}

fn take_val(argv: &[String], i: &mut usize, attached: Option<String>, name: &str) -> Result<String, String> {
    if let Some(v) = attached {
        return Ok(v);
    }
    if *i < argv.len() {
        let t = &argv[*i];
        // argparse 规则：以 - 开头的下一个 token 视为选项，除非像负数
        if t == "-" || !t.starts_with('-') || t.parse::<f64>().is_ok() {
            let v = t.clone();
            *i += 1;
            return Ok(v);
        }
    }
    Err(format!("argument {}: expected one argument", name))
}

pub fn parse_args_from(argv: &[String]) -> ParseOutcome {
    let mut a = Args::new();
    let mut i = 0usize;
    let mut only_pos = false;
    while i < argv.len() {
        let s = argv[i].clone();
        i += 1;
        if only_pos || s == "-" || !s.starts_with('-') {
            a.paths.push(s);
            continue;
        }
        if s == "--" {
            only_pos = true;
            continue;
        }
        if s == "-h" || s == "--help" {
            return ParseOutcome::Help;
        }
        if s.starts_with("--") {
            let (name, attached) = split_eq(&s);
            let r: Result<(), String> = match name {
                "--stdout" => { flag_no_val(&s, &attached).map(|_| { a.stdout_mode = true; }) }
                "--index" => { flag_no_val(&s, &attached).map(|_| { a.index = true; }) }
                "--jp" => { flag_no_val(&s, &attached).map(|_| { a.jp = true; }) }
                "--keep-empty" => { flag_no_val(&s, &attached).map(|_| { a.keep_empty = true; }) }
                "--escape-newlines" => { flag_no_val(&s, &attached).map(|_| { a.escape_newlines = true; }) }
                "--output" => take_val(argv, &mut i, attached, "--output").map(|v| { a.output = Some(v); }),
                "--outdir" => take_val(argv, &mut i, attached, "--outdir").map(|v| { a.outdir = v; }),
                _ => Err(format!("unrecognized arguments: {}", s)),
            };
            if let Err(e) = r {
                return ParseOutcome::Error(e);
            }
        } else if s.starts_with("-o") {
            let attached = if s.len() > 2 { Some(s[2..].to_string()) } else { None };
            match take_val(argv, &mut i, attached, "-o") {
                Ok(v) => a.output = Some(v),
                Err(e) => return ParseOutcome::Error(e),
            }
        } else {
            return ParseOutcome::Error(format!("unrecognized arguments: {}", s));
        }
    }
    if a.paths.is_empty() {
        return ParseOutcome::Error("the following arguments are required: paths".to_string());
    }
    ParseOutcome::Ok(a)
}

// ---------------- 基础 ----------------

fn u(d: &[u8], p: usize, n: usize) -> usize {
    let mut v = 0usize;
    for i in 0..n {
        v |= (d[p + i] as usize) << (8 * i);
    }
    v
}

// PSB 偏移表:
//   [count_width_code][count][entry_width_code][entries...]
//   count_width_code: 0x0d=u8, 0x0e=u16, 0x0f=u24, 0x10=u32
//   entry_width_code: 0x0c=0, 0x0d=1, 0x0e=2, 0x0f=3, 0x10=4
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

// ---------------- 字符串表 ----------------

fn try_string_table(d: &[u8], tab: usize, data: usize, h: &[usize; 8]) -> Option<Vec<String>> {
    if !(0 < tab && tab < data && data <= d.len()) {
        return None;
    }
    let (offs, base) = read_table(d, tab, data).ok()?;
    // 偏移表结束后应正好进入字符串数据区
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

pub fn extract_strings(path: &str) -> Result<Vec<String>, String> {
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
    // 已确认的 v2 布局: h[2]=偏移表, h[3]=字符串数据
    let mut candidates: Vec<(usize, usize)> = vec![(h[2], h[3])];
    // 兜底：尝试 header 里其他偏移组合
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

// ---------------- 通配符（内置 glob，零依赖） ----------------

fn has_magic(s: &str) -> bool {
    s.contains('*') || s.contains('?') || s.contains('[')
}

// fnmatch 语义: * ? [seq] [!seq]，未闭合的 [ 按字面处理
fn match_chars(mut n: &[char], mut p: &[char]) -> bool {
    while !p.is_empty() {
        match p[0] {
            '*' => {
                let mut k = 1;
                while k < p.len() && p[k] == '*' {
                    k += 1;
                }
                let rest = &p[k..];
                if rest.is_empty() {
                    return true;
                }
                for i in 0..(n.len() + 1) {
                    if match_chars(&n[i..], rest) {
                        return true;
                    }
                }
                return false;
            }
            '?' => {
                if n.is_empty() {
                    return false;
                }
                n = &n[1..];
                p = &p[1..];
            }
            '[' => {
                if n.is_empty() {
                    return false;
                }
                let mut k = 1;
                let neg = k < p.len() && p[k] == '!';
                if neg {
                    k += 1;
                }
                let start = k;
                if k < p.len() && p[k] == ']' {
                    k += 1;
                }
                while k < p.len() && p[k] != ']' {
                    k += 1;
                }
                if k >= p.len() {
                    if n[0] != '[' {
                        return false;
                    }
                    n = &n[1..];
                    p = &p[1..];
                    continue;
                }
                let items = &p[start..k];
                let mut hit = false;
                let mut j = 0;
                while j < items.len() {
                    if j + 2 < items.len() && items[j + 1] == '-' {
                        if items[j] <= n[0] && n[0] <= items[j + 2] {
                            hit = true;
                        }
                        j += 3;
                    } else {
                        if items[j] == n[0] {
                            hit = true;
                        }
                        j += 1;
                    }
                }
                if hit == neg {
                    return false;
                }
                n = &n[1..];
                p = &p[k + 1..];
            }
            c => {
                if n.is_empty() || n[0] != c {
                    return false;
                }
                n = &n[1..];
                p = &p[1..];
            }
        }
    }
    n.is_empty()
}

pub fn fnmatch(name: &str, pat: &str) -> bool {
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pat.chars().collect();
    match_chars(&n, &p)
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else if prefix == "/" {
        format!("/{}", name)
    } else {
        format!("{}/{}", prefix, name)
    }
}

fn lexists(p: &str) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn is_dir(p: &str) -> bool {
    fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

// 返回 (名字, 是否为真实目录, 是否符号链接)，按名字排序保证确定性
fn list_dir(prefix: &str) -> Vec<(String, bool, bool)> {
    let dir = if prefix.is_empty() { "." } else { prefix };
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for ent in rd {
            if let Ok(ent) = ent {
                let name = ent.file_name().to_string_lossy().into_owned();
                if let Ok(ft) = ent.file_type() {
                    v.push((name, ft.is_dir(), ft.is_symlink()));
                }
            }
        }
    }
    v.sort();
    v
}

fn push_final(out: &mut Vec<String>, p: String, trailing: bool) {
    if trailing {
        if is_dir(&p) {
            if p.ends_with('/') {
                out.push(p);
            } else {
                out.push(format!("{}/", p));
            }
        }
    } else {
        out.push(p);
    }
}

fn walk(prefix: &str, comps: &[&str], trailing: bool, out: &mut Vec<String>, depth: usize, star_emit: bool) {
    if depth > 64 {
        return;
    }
    if comps.is_empty() {
        let eff = if prefix.is_empty() { "." } else { prefix };
        if lexists(eff) {
            push_final(out, prefix.to_string(), trailing);
        }
        return;
    }
    let c = comps[0];
    let rest = &comps[1..];
    if c == "**" {
        // 零层目录：当前目录直接匹配剩余部分；** 为末段时返回目录本身（带尾斜杠，与 Python 一致）
        if rest.is_empty() {
            if star_emit && !prefix.is_empty() && lexists(prefix) {
                if prefix.ends_with('/') {
                    out.push(prefix.to_string());
                } else {
                    out.push(format!("{}/", prefix));
                }
            }
        } else {
            walk(prefix, rest, trailing, out, depth + 1, true);
        }
        for (name, isdir, issym) in list_dir(prefix) {
            if name.starts_with('.') {
                continue; // 隐藏文件不参与通配
            }
            let np = join_path(prefix, &name);
            if rest.is_empty() {
                push_final(out, np.clone(), trailing);
            }
            if isdir && !issym {
                walk(&np, comps, trailing, out, depth + 1, false); // 继续 **（不再重复输出目录本身）
            } else if !rest.is_empty() && is_dir(&np) {
                walk(&np, rest, trailing, out, depth + 1, true); // 符号链接目录：** 不深入，但剩余部分可匹配
            }
        }
    } else if has_magic(c) {
        for (name, _isdir, _issym) in list_dir(prefix) {
            if name.starts_with('.') && !c.starts_with('.') {
                continue;
            }
            if fnmatch(&name, c) {
                let np = join_path(prefix, &name);
                if rest.is_empty() {
                    push_final(out, np, trailing);
                } else if is_dir(&np) {
                    walk(&np, rest, trailing, out, depth + 1, true);
                }
            }
        }
    } else {
        let np = join_path(prefix, c);
        if rest.is_empty() {
            if lexists(&np) {
                push_final(out, np, trailing);
            }
        } else {
            walk(&np, rest, trailing, out, depth + 1, true);
        }
    }
}

pub fn glob_expand(pat: &str) -> Vec<String> {
    let mut out = Vec::new();
    if pat.is_empty() {
        return out;
    }
    let (root, body) = if pat.starts_with('/') {
        ("/", pat.trim_start_matches('/'))
    } else {
        ("", pat)
    };
    let trailing = body.ends_with('/');
    let comps: Vec<&str> = body.split('/').filter(|s| !s.is_empty()).collect();
    walk(root, &comps, trailing, &mut out, 0, true);
    out.retain(|p| !p.is_empty());
    out.sort();
    out.dedup();
    out
}

// ---------------- 文件/通配符 ----------------

pub fn expand_paths(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for a in args {
        let matches = if has_magic(a) {
            let m = glob_expand(a);
            if m.is_empty() { vec![a.clone()] } else { m }
        } else {
            vec![a.clone()]
        };
        for p in matches {
            if seen.insert(p.clone()) {
                out.push(p);
            }
        }
    }
    out
}

fn is_psb(path: &str) -> bool {
    if let Ok(mut f) = fs::File::open(path) {
        let mut buf = [0u8; 4];
        if f.read_exact(&mut buf).is_ok() {
            return &buf[..] == &b"PSB\0"[..];
        }
    }
    false
}

pub fn default_out_name(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let low = name.to_lowercase();
    // ky02_1.txt.scn -> ky02_1.txt
    if low.ends_with(".txt.scn") {
        return format!("{}.txt", &name[..name.len() - 8]);
    }
    // xxx.scn -> xxx.txt
    if low.ends_with(".scn") {
        return format!("{}.txt", &name[..name.len() - 4]);
    }
    // 其他 -> 原名.txt（splitext 语义：开头的点不算扩展名）
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => &name[..],
    };
    format!("{}.txt", stem)
}

// 词法 abspath（不解析符号链接，与 Python os.path.abspath 一致）
pub fn abspath(p: &str) -> String {
    let full = if p.starts_with('/') {
        p.to_string()
    } else {
        let cwd = env::current_dir()
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string());
        format!("{}/{}", cwd, p)
    };
    let mut parts: Vec<&str> = Vec::new();
    for c in full.split('/') {
        match c {
            "" | "." => {}
            ".." => { parts.pop(); }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

// ---------------- 输出 ----------------

fn has_jp(s: &str) -> bool {
    for c in s.chars() {
        if (c >= '\u{3040}' && c <= '\u{30ff}')
            || (c >= '\u{4e00}' && c <= '\u{9fff}')
            || (c >= '\u{ff00}' && c <= '\u{ffef}')
        {
            return true;
        }
    }
    false
}

pub fn for_each_line<F>(strings: &[String], a: &Args, mut f: F) -> io::Result<()>
where
    F: FnMut(String) -> io::Result<()>,
{
    for (i, s0) in strings.iter().enumerate() {
        if s0.is_empty() && !a.keep_empty {
            continue;
        }
        if a.jp && !has_jp(s0) {
            continue;
        }
        let s = if a.escape_newlines {
            s0.replace("\r\n", "\\n").replace('\n', "\\n").replace('\r', "\\n")
        } else {
            s0.clone()
        };
        let line = if a.index { format!("{:04}\t{}", i, s) } else { s };
        f(line)?;
    }
    Ok(())
}

pub fn run(args: &Args) -> i32 {
    let paths = expand_paths(&args.paths);
    let mut psb_files: Vec<String> = Vec::new();
    let mut skipped = 0;
    for p in paths {
        if !Path::new(&p).is_file() {
            continue;
        }
        if is_psb(&p) {
            psb_files.push(p);
        } else {
            skipped += 1;
        }
    }
    if psb_files.is_empty() {
        eprintln!("没有找到 PSB 文件。");
        return 1;
    }

    // 管道模式
    if args.stdout_mode {
        let stdout = io::stdout();
        let mut lock = stdout.lock();
        for p in &psb_files {
            let strings = match extract_strings(p) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("[跳过] {}: {}", p, e);
                    continue;
                }
            };
            if let Err(e) = for_each_line(&strings, args, |line| writeln!(lock, "{}", line)) {
                if e.kind() == io::ErrorKind::BrokenPipe {
                    return 0; // 下游关闭管道（如 | head），静默退出
                }
                return 1;
            }
        }
        return 0;
    }

    if let Err(e) = fs::create_dir_all(&args.outdir) {
        eprintln!("{}", e);
        return 1;
    }

    // 确定输出列表
    let outputs: Vec<(String, String)> = if let Some(ref o) = args.output {
        if psb_files.len() != 1 {
            eprintln!("-o 只支持单文件；多文件请用 --outdir。");
            return 1;
        }
        if let Some(parent) = Path::new(o).parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = fs::create_dir_all(parent) {
                    eprintln!("{}", e);
                    return 1;
                }
            }
        }
        vec![(psb_files[0].clone(), o.clone())]
    } else {
        let mut v = Vec::new();
        for p in &psb_files {
            let mut out = join_path(&args.outdir, &default_out_name(p));
            // 防止输入本身叫 xxx.txt 时覆盖原文件
            if abspath(&out) == abspath(p) {
                let base = Path::new(p)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.clone());
                out = join_path(&args.outdir, &format!("{}.txt", base));
            }
            v.push((p.clone(), out));
        }
        v
    };

    let mut ok = 0;
    for (p, out) in &outputs {
        let strings = match extract_strings(p) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[失败] {}: {}", p, e);
                continue;
            }
        };
        let file = match fs::File::create(out) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let mut w = BufWriter::new(file);
        let res = for_each_line(&strings, args, |line| writeln!(w, "{}", line));
        let res = res.and_then(|_| w.flush());
        if let Err(e) = res {
            eprintln!("{}", e);
            return 1;
        }
        ok += 1;
        eprintln!("{} -> {}  ({} 条)", p, out, strings.len());
    }
    eprintln!("完成：成功 {}，跳过非 PSB {}", ok, skipped);
    0
}

fn main() {
    let argv: Vec<String> = env::args().skip(1).collect();
    match parse_args_from(&argv) {
        ParseOutcome::Help => {
            print!("{}", HELP);
        }
        ParseOutcome::Error(m) => {
            eprintln!("usage: psb_all [-h] [-o OUTPUT] [--outdir OUTDIR] [--stdout] [--index] [--jp]");
            eprintln!("               [--keep-empty] [--escape-newlines] paths [paths ...]");
            eprintln!("psb_all: error: {}", m);
            process::exit(2);
        }
        ParseOutcome::Ok(a) => {
            process::exit(run(&a));
        }
    }
}

// ---------------- 单元测试（cargo test / rustc --test） ----------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fnmatch() {
        assert!(fnmatch("ky02_1.txt.scn", "*.txt.scn"));
        assert!(fnmatch("a.scn", "?.scn"));
        assert!(fnmatch("b.scn", "[a-c].scn"));
        assert!(!fnmatch("d.scn", "[a-c].scn"));
        assert!(fnmatch("d.scn", "[!a-c].scn"));
        assert!(fnmatch("a[b", "a[b")); // 未闭合 [ 按字面
        assert!(fnmatch(".hid", "*")); // 隐藏文件过滤在 walk 层处理，fnmatch 本身不管
    }

    #[test]
    fn test_out_name() {
        assert_eq!(default_out_name("x/ky02_1.txt.scn"), "ky02_1.txt");
        assert_eq!(default_out_name("a.scn"), "a.txt");
        assert_eq!(default_out_name("a.bin"), "a.txt");
        assert_eq!(default_out_name(".hidden"), ".hidden.txt");
        assert_eq!(default_out_name("noext"), "noext.txt");
    }

    #[test]
    fn test_jp() {
        assert!(has_jp("こんにちは"));
        assert!(has_jp("漢字"));
        assert!(has_jp("全角Ａ"));
        assert!(!has_jp("ascii only"));
    }

    #[test]
    fn test_abspath() {
        assert_eq!(abspath("/a/b/../c/./d"), "/a/c/d");
        assert_eq!(abspath("/../.."), "/");
    }
}
