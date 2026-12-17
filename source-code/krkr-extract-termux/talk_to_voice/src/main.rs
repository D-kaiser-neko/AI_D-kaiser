mod psb;

use anyhow::{bail, Context, Result};
use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use walkdir::WalkDir;

const INDEX_VERSION: &str = "v1";

// ============================================================
// CLI
// ============================================================
#[derive(Parser, Debug)]
#[command(name = "krkr-voice", version, about = "KRKR 对话语音提取工具")]
struct Args {
    /// 根目录（含 scn/ txt/ voice/）
    #[arg(short, long, default_value = ".")]
    root: PathBuf,

    /// scn 源目录（相对 root 或绝对路径；默认 <root>/scn）
    #[arg(long)]
    scn: Option<PathBuf>,

    /// txt 目录（相对 root 或绝对路径；未指定时自动扫描）
    #[arg(long)]
    txt: Option<PathBuf>,

    /// 语音目录
    #[arg(long, default_value = "voice")]
    voice: PathBuf,

    /// 输出目录
    #[arg(short, long, default_value = "OUT")]
    out: PathBuf,

    /// 索引文件路径
    #[arg(long)]
    index: Option<PathBuf>,

    /// 强制重新生成索引
    #[arg(long)]
    rescan: bool,

    /// 跳过自动解密
    #[arg(long)]
    no_decrypt: bool,

    /// 强制重新解密（即使 txt/ 已有文件）
    #[arg(long)]
    force_decrypt: bool,

    /// 人物筛选（逗号分隔）
    #[arg(long, value_delimiter = ',')]
    sb: Vec<String>,

    /// 对话内容正则
    #[arg(long)]
    text: Option<String>,

    /// 仅打印，不复制
    #[arg(long)]
    dry_run: bool,

    /// 只统计不复制
    #[arg(long)]
    stats: bool,

    /// 禁用交互
    #[arg(long)]
    no_interactive: bool,

    /// 并行复制线程数（1~64，默认 4）
    #[arg(short = 'j', long, default_value_t = 4)]
    jobs: usize,
}

// ============================================================
// 数据结构
// ============================================================
struct Index {
    voices: HashMap<String, VoiceEntry>,
    dialogues: Vec<DialogueEntry>,
}

#[derive(Clone)]
struct VoiceEntry {
    section: String,
    path: PathBuf,
}

#[derive(Clone)]
struct DialogueEntry {
    section: String,
    content: String,
    filename: String,
}

// ============================================================
// 主流程
// ============================================================
fn main() -> Result<()> {
    let mut args = Args::parse();
    if args.jobs == 0 || args.jobs > 64 {
        bail!("--jobs 必须在 1~64 之间，当前 {}", args.jobs);
    }

    let is_tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let interactive = is_tty && !args.no_interactive;

    let root = args
        .root
        .canonicalize()
        .with_context(|| format!("root 路径无效: {}", args.root.display()))?;

    let voice_dir = resolve_rel(&root, &args.voice);
    if !voice_dir.is_dir() {
        bail!("语音目录不存在: {}", voice_dir.display());
    }
    let index_path = args
        .index
        .clone()
        .unwrap_or_else(|| root.join(".krkr-cache/index.tsv"));

    // ── 0. 自动解密 scn → txt（在加载索引之前） ──
    let decrypted_txt = if args.no_decrypt {
        None
    } else {
        auto_decrypt(&args, &root)?
    };

    // 1. 加载/构建索引
    let index = load_or_build(
        &args,
        &root,
        &voice_dir,
        &index_path,
        interactive,
        decrypted_txt.as_deref(),
    )?;

    // 2. 交互
    if interactive && args.sb.is_empty() && args.text.is_none() && !args.stats {
        interactive_prompt(&mut args, &index)?;
    }

    // 3. ★ 关键修复：out_dir 在交互之后计算
    let out_dir = resolve_rel(&root, &args.out);

    // 4. stats
    if args.stats {
        print_stats(&index);
        return Ok(());
    }

    // 5. 筛选
    let text_re = args
        .text
        .as_ref()
        .map(|s| Regex::new(s).with_context(|| format!("无效正则: {}", s)))
        .transpose()?;

    let sb_set: HashSet<String> = args.sb.iter().cloned().collect();

    let filtered: Vec<&DialogueEntry> = index
        .dialogues
        .iter()
        .filter(|e| {
            if !sb_set.is_empty() && !sb_set.contains(&e.section) {
                return false;
            }
            if let Some(re) = &text_re {
                if !re.is_match(&e.content) {
                    return false;
                }
            }
            true
        })
        .collect();

    eprintln!("筛选后: {} 条对话", filtered.len());
    if filtered.is_empty() {
        return Ok(());
    }

    // 6. 规划任务
    let mut used_names: HashSet<String> = HashSet::new();
    let mut tasks: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut missing = 0usize;
    let mut empty = 0usize;

    for entry in &filtered {
        let Some(voice) = index.voices.get(&entry.filename) else {
            eprintln!("缺少语音: {}", entry.filename);
            missing += 1;
            continue;
        };
        let base = sanitize_filename(&entry.content);
        if base.is_empty() {
            eprintln!("空文件名，跳过: {}", entry.filename);
            empty += 1;
            continue;
        }
        let dest = unique_name(&out_dir, &base, &mut used_names);
        tasks.push((voice.path.clone(), dest));
    }

    if args.dry_run {
        for (src, dst) in &tasks {
            println!("{} -> {}", src.display(), dst.display());
        }
        return Ok(());
    }

    fs::create_dir_all(&out_dir)
        .with_context(|| format!("无法创建输出目录: {}", out_dir.display()))?;

    // 7. ★ 优化 2：独立线程池限制并行度
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(args.jobs)
        .thread_name(|i| format!("krkr-copy-{}", i))
        .build()
        .context("无法创建线程池")?;

    eprintln!(
        "开始复制: {} 个文件，{} 线程 → {}",
        tasks.len(),
        args.jobs,
        out_dir.display()
    );

    let pb = ProgressBar::new(tasks.len() as u64);
    pb.set_style(
        ProgressStyle::with_template(
            "[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({per_sec}) {msg}",
        )
        .unwrap()
        .progress_chars("=>-"),
    );
    pb.set_message("复制中");

    let copied = AtomicUsize::new(0);
    let errors = AtomicUsize::new(0);

    pool.install(|| {
        tasks.par_iter().for_each(|(src, dst)| {
            match fs::copy(src, dst) {
                Ok(_) => {
                    copied.fetch_add(1, Ordering::Relaxed);
                }
                Err(e) => {
                    eprintln!("\n复制失败: {} -> {}: {}", src.display(), dst.display(), e);
                    errors.fetch_add(1, Ordering::Relaxed);
                }
            }
            pb.inc(1);
        });
    });

    pb.finish_and_clear();
    eprintln!(
        "完成: 复制 {} 个, 失败 {} 个, 缺语音 {} 个, 空名 {} 个 → {}",
        copied.load(Ordering::Relaxed),
        errors.load(Ordering::Relaxed),
        missing,
        empty,
        out_dir.display()
    );
    Ok(())
}

// ============================================================
// 自动解密 scn → txt
// ============================================================
fn auto_decrypt(args: &Args, root: &Path) -> Result<Option<PathBuf>> {
    let scn_dir = args
        .scn
        .as_ref()
        .map(|p| resolve_rel(root, p))
        .unwrap_or_else(|| root.join("scn"));

    if !scn_dir.is_dir() {
        eprintln!("未找到 scn 目录（{}），跳过解密", scn_dir.display());
        return Ok(None);
    }

    let txt_dir = args
        .txt
        .as_ref()
        .map(|p| resolve_rel(root, p))
        .unwrap_or_else(|| root.join("txt"));

    // 是否已有 txt
    let txt_empty = !txt_dir.is_dir()
        || fs::read_dir(&txt_dir)
            .map(|mut r| r.next().is_none())
            .unwrap_or(true);

    if !args.force_decrypt && !txt_empty {
        eprintln!(
            "txt 目录已有文件，跳过解密（--force-decrypt 强制重建）: {}",
            txt_dir.display()
        );
        return Ok(Some(txt_dir));
    }

    fs::create_dir_all(&txt_dir)
        .with_context(|| format!("无法创建 txt 目录: {}", txt_dir.display()))?;

    // 收集 .scn
    let mut scn_files = Vec::new();
    for entry in WalkDir::new(&scn_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file()
            && entry.path().extension().and_then(|s| s.to_str()) == Some("scn")
        {
            scn_files.push(entry.path().to_path_buf());
        }
    }

    if scn_files.is_empty() {
        eprintln!("scn 目录里没有 .scn 文件: {}", scn_dir.display());
        return Ok(Some(txt_dir));
    }

    eprintln!(
        "开始解密: {} 个 .scn → {}",
        scn_files.len(),
        txt_dir.display()
    );

    let pb = ProgressBar::new(scn_files.len() as u64);
    pb.set_style(
        ProgressStyle::with_template(
            "[{elapsed_precise}] [{bar:40.magenta/white}] {pos}/{len} 解密中",
        )
        .unwrap()
        .progress_chars("=>-"),
    );

    let mut ok = 0usize;
    let mut fail = 0usize;

    for scn in &scn_files {
        let out_name = psb::default_out_name(scn);
        let out_path = txt_dir.join(&out_name);
        match psb::extract_strings(scn) {
            Ok(strings) => match psb::write_strings_to(&strings, &out_path) {
                Ok(_) => ok += 1,
                Err(e) => {
                    eprintln!("\n写入失败 {}: {}", out_path.display(), e);
                    fail += 1;
                }
            },
            Err(e) => {
                eprintln!("\n解密失败 {}: {}", scn.display(), e);
                fail += 1;
            }
        }
        pb.inc(1);
    }

    pb.finish_and_clear();
    eprintln!("解密完成: 成功 {}，失败 {}", ok, fail);
    Ok(Some(txt_dir))
}

// ============================================================
// 索引加载 / 构建
// ============================================================
fn load_or_build(
    args: &Args,
    root: &Path,
    voice_dir: &Path,
    index_path: &Path,
    interactive: bool,
    txt_override: Option<&Path>,
) -> Result<Index> {
    if args.rescan || !index_path.exists() {
        let idx = build_index(root, &args.txt, voice_dir, txt_override)?;
        save_index(&idx, index_path)?;
        return Ok(idx);
    }

    let meta = fs::metadata(index_path)?;
    eprintln!(
        "索引已存在: {}（{} 字节）",
        index_path.display(),
        meta.len()
    );

    if interactive {
        eprint!("是否重新扫描? [y/N] ");
        std::io::stdout().flush()?;
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)?;
        let a = s.trim().to_lowercase();
        if a == "y" || a == "yes" {
            let idx = build_index(root, &args.txt, voice_dir, txt_override)?;
            save_index(&idx, index_path)?;
            return Ok(idx);
        }
    }

    let idx = load_index(index_path)?;
    eprintln!(
        "已加载索引: {} 个语音, {} 条对话",
        idx.voices.len(),
        idx.dialogues.len()
    );
    Ok(idx)
}

fn build_index(
    root: &Path,
    txt_opt: &Option<PathBuf>,
    voice_dir: &Path,
    txt_override: Option<&Path>,
) -> Result<Index> {
    eprintln!("[1/3] 扫描语音目录: {}", voice_dir.display());
    let voices = scan_voices(voice_dir)?;
    eprintln!("      {} 个 .ogg", voices.len());

    let txt_dir = match txt_override {
        Some(d) => d.to_path_buf(),
        None => match txt_opt {
            Some(p) => resolve_rel(root, p),
            None => find_txt_dir(root)?,
        },
    };
    eprintln!("[2/3] 扫描 txt 目录: {}", txt_dir.display());

    let txt_files = collect_txt_files(&txt_dir)?;
    eprintln!("      {} 个 .txt", txt_files.len());

    eprintln!("[3/3] 解析对话...");
    let pb = ProgressBar::new(txt_files.len() as u64);
    pb.set_style(
        ProgressStyle::with_template("[{elapsed_precise}] [{bar:40.green/white}] {pos}/{len}")
            .unwrap()
            .progress_chars("=>-"),
    );

    let dialogues = scan_dialogues(&txt_files, &voices, &pb)?;
    pb.finish_and_clear();
    eprintln!("      {} 条对话", dialogues.len());

    Ok(Index { voices, dialogues })
}

fn scan_voices(voice_dir: &Path) -> Result<HashMap<String, VoiceEntry>> {
    let mut map = HashMap::new();
    for entry in WalkDir::new(voice_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ogg") {
            continue;
        }
        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if filename.is_empty() {
            continue;
        }
        let section = path
            .strip_prefix(voice_dir)
            .ok()
            .and_then(|r| r.components().next())
            .and_then(|c| c.as_os_str().to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "unknown".into());

        map.entry(filename).or_insert_with(|| VoiceEntry {
            section,
            path: path.to_path_buf(),
        });
    }
    Ok(map)
}

fn find_txt_dir(root: &Path) -> Result<PathBuf> {
    let candidate = root.join("txt");
    if candidate.is_dir() {
        return Ok(candidate);
    }
    for entry in
        fs::read_dir(root).with_context(|| format!("无法读取 root: {}", root.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let p = entry.path();
        if p.file_name()
            .and_then(|n| n.to_str())
            .map_or(true, |n| n.starts_with('.'))
        {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&p) {
            for e in rd.flatten() {
                if e.path().extension().and_then(|x| x.to_str()) == Some("txt") {
                    return Ok(p);
                }
            }
        }
    }
    bail!("找不到包含 .txt 文件的目录（root: {}）", root.display())
}

fn collect_txt_files(txt_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(txt_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file()
            && entry.path().extension().and_then(|e| e.to_str()) == Some("txt")
        {
            files.push(entry.path().to_path_buf());
        }
    }
    Ok(files)
}

fn scan_dialogues(
    txt_files: &[PathBuf],
    voices: &HashMap<String, VoiceEntry>,
    pb: &ProgressBar,
) -> Result<Vec<DialogueEntry>> {
    let mut result = Vec::new();
    for txt in txt_files {
        let content = match fs::read(txt) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("读取失败 {}: {}", txt.display(), e);
                pb.inc(1);
                continue;
            }
        };
        let text = String::from_utf8_lossy(&content);
        let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();

        for i in 0..lines.len().saturating_sub(1) {
            let Some(dialog) = extract_dialogue(lines[i]) else {
                continue;
            };
            let Some(voice_name) = extract_voice(lines[i + 1]) else {
                continue;
            };
            let filename = if voice_name.contains('.') {
                voice_name.clone()
            } else {
                format!("{}.ogg", voice_name)
            };
            let Some(voice) = voices.get(&filename) else {
                continue;
            };
            result.push(DialogueEntry {
                section: voice.section.clone(),
                content: dialog,
                filename,
            });
        }
        pb.inc(1);
    }
    Ok(result)
}

fn extract_dialogue(line: &str) -> Option<String> {
    let start = line.find('「')?;
    let end = line.rfind('」')?;
    if start >= end {
        return None;
    }
    let content = line.get(start + 3..end)?.to_string();
    if content.trim().is_empty() {
        return None;
    }
    Some(content)
}

fn extract_voice(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    let first = t.chars().next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let (base, ext) = match t.rfind('.') {
        Some(i) if i > 0 && !t[..i].contains('.') => (&t[..i], &t[i..]),
        _ => (t, ""),
    };
    if base.is_empty() {
        return None;
    }
    if !base.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    if !base.chars().last()?.is_ascii_digit() {
        return None;
    }
    match ext {
        "" | ".ogg" => Some(t.to_string()),
        _ => None,
    }
}

// ============================================================
// 索引存取
// ============================================================
fn save_index(index: &Index, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let f = fs::File::create(path).with_context(|| format!("无法写入索引: {}", path.display()))?;
    let mut w = BufWriter::new(f);

    writeln!(w, "# krkr-voice-index {}", INDEX_VERSION)?;
    writeln!(
        w,
        "# scan_ts {}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    )?;
    writeln!(w, "# voice_count {}", index.voices.len())?;
    writeln!(w, "# dialogue_count {}", index.dialogues.len())?;
    writeln!(w)?;
    writeln!(w, "[voices]")?;
    for (name, v) in &index.voices {
        writeln!(w, "{}\t{}\t{}", name, v.section, v.path.display())?;
    }
    writeln!(w)?;
    writeln!(w, "[dialogues]")?;
    for d in &index.dialogues {
        writeln!(w, "{}\t{}\t{}", d.section, d.content, d.filename)?;
    }
    w.flush()?;
    Ok(())
}

fn load_index(path: &Path) -> Result<Index> {
    let f = fs::File::open(path).with_context(|| format!("无法读取索引: {}", path.display()))?;
    let reader = BufReader::new(f);

    let mut voices = HashMap::new();
    let mut dialogues = Vec::new();
    let mut section = "";
    let mut version_ok = false;

    for line in reader.lines() {
        let line = line?;
        if line.starts_with("# krkr-voice-index ") {
            let v = line.trim_start_matches("# krkr-voice-index ").trim();
            if v == INDEX_VERSION {
                version_ok = true;
            } else {
                bail!(
                    "索引版本不匹配（找到 {}，需要 {}），请用 --rescan 重新生成",
                    v,
                    INDEX_VERSION
                );
            }
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[voices]" {
            section = "voices";
            continue;
        }
        if line == "[dialogues]" {
            section = "dialogues";
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, '\t').collect();
        if parts.len() < 3 {
            continue;
        }
        match section {
            "voices" => {
                voices.insert(
                    parts[0].to_string(),
                    VoiceEntry {
                        section: parts[1].to_string(),
                        path: PathBuf::from(parts[2]),
                    },
                );
            }
            "dialogues" => {
                dialogues.push(DialogueEntry {
                    section: parts[0].to_string(),
                    content: parts[1].to_string(),
                    filename: parts[2].to_string(),
                });
            }
            _ => {}
        }
    }
    if !version_ok {
        bail!("索引缺少版本头，请用 --rescan 重新生成");
    }
    Ok(Index { voices, dialogues })
}

// ============================================================
// 交互
// ============================================================
fn interactive_prompt(args: &mut Args, index: &Index) -> Result<()> {
    eprintln!("=== KRKR 语音提取 ===");

    let mut by_section: HashMap<&str, usize> = HashMap::new();
    for d in &index.dialogues {
        *by_section.entry(&d.section).or_insert(0) += 1;
    }
    let mut sections: Vec<_> = by_section.into_iter().collect();
    sections.sort_by(|a, b| b.1.cmp(&a.1));
    eprintln!(
        "可用人物（{} 个，按对话数排序，仅显示前 15）:",
        sections.len()
    );
    for (s, n) in sections.iter().take(15) {
        eprintln!("  {:<8} {:>5} 条", s, n);
    }
    if sections.len() > 15 {
        eprintln!("  ... 还有 {} 个", sections.len() - 15);
    }
    eprintln!();

    eprint!("目标人物（逗号分隔，如 kz,mi；回车=所有）: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let l = line.trim();
    if !l.is_empty() {
        args.sb = l
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }

    eprint!("对话内容正则（回车=所有）: ");
    std::io::stdout().flush()?;
    line.clear();
    std::io::stdin().read_line(&mut line)?;
    let l = line.trim();
    if !l.is_empty() {
        args.text = Some(l.to_string());
    }

    eprint!("输出目录（回车={}）: ", args.out.display());
    std::io::stdout().flush()?;
    line.clear();
    std::io::stdin().read_line(&mut line)?;
    let l = line.trim();
    if !l.is_empty() {
        args.out = PathBuf::from(l);
    }
    eprintln!();
    Ok(())
}

// ============================================================
// 工具
// ============================================================
fn print_stats(index: &Index) {
    println!("语音文件: {}", index.voices.len());
    println!("对话总数: {}", index.dialogues.len());
    println!();
    let mut by_section: HashMap<&str, usize> = HashMap::new();
    for d in &index.dialogues {
        *by_section.entry(&d.section).or_insert(0) += 1;
    }
    let mut v: Vec<_> = by_section.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    println!("{:<10} {:>8}", "人物", "对话数");
    println!("{}", "-".repeat(20));
    for (s, n) in v {
        println!("{:<10} {:>8}", s, n);
    }
}

fn resolve_rel(root: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

fn sanitize_filename(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\r' | '\n' | '\0' => {
                out.push('_')
            }
            '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    let mut s = out.trim().to_string();
    while s.starts_with('.') {
        s.remove(0);
    }
    while s.ends_with('.') {
        s.pop();
    }
    if s.len() > 200 {
        let mut cut = 200;
        while cut > 0 && !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s = s.trim_end().to_string();
    }
    s
}

fn unique_name(out: &Path, base: &str, used: &mut HashSet<String>) -> PathBuf {
    let mut n: u32 = 0;
    loop {
        let candidate = if n == 0 {
            format!("{}.ogg", base)
        } else {
            format!("{}_{}.ogg", base, n)
        };
        if !used.contains(&candidate) && !out.join(&candidate).exists() {
            used.insert(candidate.clone());
            return out.join(candidate);
        }
        n += 1;
    }
}