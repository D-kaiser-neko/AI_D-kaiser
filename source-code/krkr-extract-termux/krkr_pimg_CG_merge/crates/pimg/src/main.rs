mod img;
mod psb;
mod see;

use anyhow::{anyhow, bail, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use psb::*;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

static STOP: AtomicBool = AtomicBool::new(false);
pub fn stop() -> bool { STOP.load(Ordering::SeqCst) }

#[derive(Parser)]
#[command(name = "pimg", version, about = "PSB/PIMG 分层 CG 提取与合并")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Copy, Clone, PartialEq, ValueEnum)]
enum Layout { Auto, Flat, Mirror }

#[derive(Copy, Clone, PartialEq, ValueEnum)]
enum Prog { Auto, Always, Never }

#[derive(Args, Clone)]
struct Common {
    #[arg(short = 'j', long, default_value_t = 0, help = "并行线程数，0=自动")]
    jobs: usize,
    #[arg(short = 'c', long, default_value_t = 1, help = "PNG 压缩 0-9")]
    compress: u8,
    #[arg(long)] bin_dir: Option<PathBuf>,
    #[arg(long, help = "强制底图层名或 layer_id")] base: Option<String>,
    #[arg(long, help = "底图映射 JSON")] base_map: Option<PathBuf>,
    #[arg(long)] no_base_map: bool,
    #[arg(long, help = "跳过 visible=0 的遮罩（底图永不跳过）")] skip_hidden: bool,
    #[arg(long)] resume: bool,
    #[arg(long, value_enum, default_value_t = Layout::Auto)] layout: Layout,
    #[arg(long, value_enum, default_value_t = Prog::Auto)] progress: Prog,
    #[arg(long)] no_cache: bool,
    #[arg(short = 'q', long)] quiet: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// 提取并合并：底图 + 每个遮罩各一张
    Merge { inputs: Vec<String>, #[arg(short, long)] output: PathBuf, #[command(flatten)] c: Common },
    /// 只输出底图
    Base { inputs: Vec<String>, #[arg(short, long)] output: PathBuf, #[command(flatten)] c: Common },
    /// 拆分：默认原样导出 WebP
    Split { inputs: Vec<String>, #[arg(short, long)] output: PathBuf,
            #[arg(long, help = "转 PNG 而非原始 WebP")] png: bool, #[command(flatten)] c: Common },
    /// 底图修复：每个候选底图各出一张 + 联系表
    Repair { inputs: Vec<String>, #[arg(short, long)] output: PathBuf,
             #[arg(long)] with_part: bool, #[command(flatten)] c: Common },
    /// 交互预览
    See { inputs: Vec<String>, #[arg(short, long)] output: Option<PathBuf>, #[command(flatten)] c: Common },
    /// 打印图层表与底图判定
    Info { inputs: Vec<String>, #[arg(long)] json: bool, #[command(flatten)] c: Common },
    /// 与参考图目录比对资源完整性
    Verify { inputs: Vec<String>, reference: PathBuf, #[command(flatten)] c: Common },
    /// 缓存管理
    Cache { #[command(subcommand)] action: CacheCmd },
    /// 环境自检
    Doctor { #[arg(long)] bin_dir: Option<PathBuf> },
}

#[derive(Subcommand)]
enum CacheCmd { Clear, Info }

#[derive(PartialEq, Copy, Clone)]
enum Mode { Merge, Base, Split, Repair }

struct Plan {
    path: PathBuf,
    stem: String,
    model: Model,
    parts: Vec<usize>,
    outs: usize,
    confident: bool,
    skip: bool,
}

fn threads(c: &Common) -> usize {
    if c.jobs > 0 { c.jobs }
    else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(4) }
}

fn bar(len: u64, p: Prog, tpl: &str) -> ProgressBar {
    use std::io::IsTerminal;
    let pb = ProgressBar::new(len);
    let hidden = matches!(p, Prog::Never)
        || (matches!(p, Prog::Auto) && !std::io::stderr().is_terminal());
    pb.set_draw_target(if hidden { ProgressDrawTarget::hidden() }
                       else { ProgressDrawTarget::stderr_with_hz(8) });
    let st = ProgressStyle::with_template(tpl).unwrap_or_else(|_| ProgressStyle::default_bar());
    pb.set_style(st.progress_chars("##-"));
    pb.enable_steady_tick(std::time::Duration::from_millis(150));
    pb
}

fn load_bmap(c: &Common) -> HashMap<String, String> {
    if c.no_base_map { return HashMap::new(); }
    let p = c.base_map.clone().unwrap_or_else(|| PathBuf::from("pimg_bases.json"));
    std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst)).ok();
    match cli.cmd {
        Cmd::Cache { action } => {
            let c = Cache::open()?;
            match action {
                CacheCmd::Clear => { let _ = std::fs::remove_dir_all(&c.root); println!("已清空 {}", c.root.display()); }
                CacheCmd::Info => println!("{}  {:.1} MB", c.root.display(), c.size() as f64 / 1048576.0),
            }
            Ok(())
        }
        Cmd::Doctor { bin_dir } => {
            println!("CPU 逻辑核: {}", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0));
            match find_bins(bin_dir.as_deref()) {
                Ok(b) => {
                    println!("psb-dump      : {}", b.dump.display());
                    println!("psb-resources : {}", b.resources.display());
                }
                Err(e) => println!("二进制: ✗ {:#}", e),
            }
            match Cache::open() {
                Ok(c) => println!("缓存          : {} ({:.1} MB)", c.root.display(), c.size() as f64 / 1048576.0),
                Err(e) => println!("缓存: ✗ {:#}", e),
            }
            println!("终端          : {:?}  TERM={:?}", crossterm::terminal::size().ok(),
                     std::env::var("TERM").unwrap_or_default());
            Ok(())
        }
        Cmd::Info { inputs, json, c } => cmd_info(&inputs, json, &c),
        Cmd::Verify { inputs, reference, c } => cmd_verify(&inputs, &reference, &c),
        Cmd::See { inputs, output, c } => cmd_see(&inputs, output, &c),
        Cmd::Merge { inputs, output, c } => batch(&inputs, &output, &c, Mode::Merge, false),
        Cmd::Base { inputs, output, c } => batch(&inputs, &output, &c, Mode::Base, false),
        Cmd::Split { inputs, output, png, c } => batch(&inputs, &output, &c, Mode::Split, png),
        Cmd::Repair { inputs, output, with_part, c } => batch(&inputs, &output, &c, Mode::Repair, with_part),
    }
}

fn phase1(files: &[PathBuf], bins: &Bins, cache: &Cache, c: &Common, mode: Mode,
          out: &Path, bmap: &HashMap<String, String>, mirror: bool, common: &Path) -> Result<Vec<Plan>> {
    let pb = bar(files.len() as u64, c.progress, "{spinner:.cyan} 解析 {pos}/{len} {elapsed_precise}");
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads(c)).build()?;
    let plans: Vec<Result<Plan>> = pool.install(|| {
        files.par_iter().map(|f| -> Result<Plan> {
            if stop() { bail!("中断"); }
            let model = dump_json(f, bins, cache, !c.no_cache)?;
            let stem = f.file_stem().unwrap().to_string_lossy().to_string();
            let forced = c.base.as_deref().or_else(|| bmap.get(&stem).map(|s| s.as_str()));
            let (base, _) = choose_base(&model, forced);
            let confident = base.is_some();
            let usable = model.usable();
            let parts: Vec<usize> = match mode {
                Mode::Split => usable.clone(),
                _ => usable.iter().copied()
                    .filter(|&i| Some(i) != base && (!c.skip_hidden || model.js.layers[i].visible != 0))
                    .collect(),
            };
            let outs = match mode {
                Mode::Split => parts.len(),
                Mode::Base => 1,
                Mode::Repair => model.candidates().len(),
                Mode::Merge => if parts.is_empty() { 1 } else { parts.len() + 1 },
            };
            let rel = f.strip_prefix(common).ok()
                .and_then(|r| r.parent().map(|p| p.to_path_buf())).unwrap_or_default();
            let od = if mirror { out.join(&rel) } else { out.to_path_buf() };
            let skip = c.resume && mode == Mode::Merge
                && (od.join(format!("{}_base.png", stem)).is_file()
                    || od.join(format!("{}.png", stem)).is_file());
            pb.inc(1);
            Ok(Plan { path: f.clone(), stem, model, parts, outs, confident, skip })
        }).collect()
    });
    pb.finish_and_clear();
    let mut ok = Vec::new();
    for p in plans {
        match p {
            Ok(p) => ok.push(p),
            Err(e) => if !stop() { eprintln!("✗ {:#}", e); },
        }
    }
    Ok(ok)
}

fn batch(inputs: &[String], out: &Path, c: &Common, mode: Mode, flag: bool) -> Result<()> {
    let bins = Arc::new(find_bins(c.bin_dir.as_deref())?);
    let cache = Arc::new(Cache::open()?);
    cache.sweep();
    let files = collect(inputs)?;
    if files.is_empty() { bail!("没找到 PIMG 文件"); }
    std::fs::create_dir_all(out)?;
    let bmap = load_bmap(c);
    let mut sc: HashMap<String, usize> = HashMap::new();
    for f in &files {
        *sc.entry(f.file_stem().unwrap().to_string_lossy().to_string()).or_default() += 1;
    }
    let mirror = match c.layout {
        Layout::Mirror => true,
        Layout::Flat => false,
        Layout::Auto => sc.values().any(|&v| v > 1),
    };
    let common = common_parent(&files);
    let outdir = if mode == Mode::Repair { out.join("底图修复") } else { out.to_path_buf() };
    std::fs::create_dir_all(&outdir)?;

    let t0 = std::time::Instant::now();
    let plans = phase1(&files, &bins, &cache, c, mode, &outdir, &bmap, mirror, &common)?;
    let total: u64 = plans.iter().filter(|p| !p.skip).map(|p| p.outs as u64).sum();
    let nfiles = plans.iter().filter(|p| !p.skip).count();
    let done = AtomicUsize::new(0);
    let pb = Arc::new(bar(total, c.progress,
        "{prefix:.bold} {bar:24.cyan/dim} {pos}/{len} {msg} {elapsed_precise} ETA {eta}"));

    let spawn = |ps: &Vec<Plan>, j: usize| -> std::thread::JoinHandle<Result<PathBuf>> {
        let b = bins.clone();
        let ca = cache.clone();
        let p = ps[j].path.clone();
        let tag = ps[j].stem.clone();
        std::thread::spawn(move || {
            let d = ca.tmp_dir(&tag)?;
            extract(&p, &b, &d)?;
            Ok(d)
        })
    };

    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads(c)).build()?;
    let mut errs = 0usize;
    let mut npng = 0usize;
    let mut next_spawn = 0usize;
    let mut pending: VecDeque<(usize, std::thread::JoinHandle<Result<PathBuf>>)> = VecDeque::new();

    for (i, plan) in plans.iter().enumerate() {
        if stop() { break; }
        while pending.len() < 2 && next_spawn < plans.len() {
            let j = next_spawn;
            next_spawn += 1;
            if plans[j].skip { continue; }
            pending.push_back((j, spawn(&plans, j)));
        }
        if plan.skip { continue; }

        let rd = if pending.front().map(|(j, _)| *j == i).unwrap_or(false) {
            let (_, h) = pending.pop_front().unwrap();
            h.join().map_err(|_| anyhow!("预取线程崩溃"))?
        } else {
            cache.tmp_dir(&plan.stem).and_then(|d| extract(&plan.path, &bins, &d).map(|_| d))
        };
        let rd = match rd {
            Ok(d) => d,
            Err(e) => { errs += 1; pb.println(format!("✗ {}: {:#}", plan.stem, e)); continue; }
        };

        let rel = plan.path.strip_prefix(&common).ok()
            .and_then(|r| r.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        let od = if mirror { outdir.join(&rel) } else { outdir.clone() };
        pb.set_prefix(format!("[{}/{}]", done.load(Ordering::Relaxed), nfiles));
        pb.set_message(plan.stem.clone());
        let fc = c.base.as_deref().or_else(|| bmap.get(&plan.stem).map(|s| s.as_str()));
        let r = render(plan, &rd, &od, c, mode, flag, &pb, &pool, fc);
        let _ = std::fs::remove_dir_all(&rd);
        match r {
            Ok(n) => {
                npng += n;
                if !c.quiet {
                    let w = if !plan.confident && mode == Mode::Merge { " ⚠底图待审" } else { "" };
                    pb.println(format!("✓ {:<22} {} 张{}", plan.stem, n, w));
                }
            }
            Err(e) => { errs += 1; pb.println(format!("✗ {}: {:#}", plan.stem, e)); }
        }
        done.fetch_add(1, Ordering::Relaxed);
        pb.set_prefix(format!("[{}/{}]", done.load(Ordering::Relaxed), nfiles));
    }

    for (_, h) in pending {
        if let Ok(Ok(d)) = h.join() { let _ = std::fs::remove_dir_all(d); }
    }
    pb.finish_and_clear();
    cache.sweep();
    if stop() {
        eprintln!("已中断: {} 张, {:.1}s", npng, t0.elapsed().as_secs_f64());
        std::process::exit(130);
    }
    println!("—— {} 文件, {} 输出, {} 错误, {:.1}s → {}",
             nfiles, npng, errs, t0.elapsed().as_secs_f64(), outdir.display());
    Ok(())
}

/// 与 Python 版一致：全画布层中「最后一个 visible」，无 visible 则取「最后一个」
fn choose_base(m: &Model, forced: Option<&str>) -> (Option<usize>, String) {
    if let Some(f) = forced {
        if let Some(i) = m.base(Some(f)) { return (Some(i), format!("手动{}", f)); }
    }
    let full: Vec<usize> = m.usable().into_iter().filter(|&i| m.full(i)).collect();
    if full.is_empty() { return (None, "无底".into()); }
    let vis: Vec<usize> = full.iter().copied()
        .filter(|&i| m.js.layers[i].visible != 0).collect();
    match vis.last() {
        Some(&i) => (Some(i), "vis".into()),
        None => (Some(*full.last().unwrap()), "末层".into()),
    }
}

fn render(plan: &Plan, rd: &Path, od: &Path, c: &Common, mode: Mode, flag: bool,
          pb: &Arc<ProgressBar>, pool: &rayon::ThreadPool, forced: Option<&str>) -> Result<usize> {
    let m = &plan.model;
    let (w, h) = (m.js.width, m.js.height);
    let load = |i: usize| -> Result<image::RgbaImage> {
        let b = std::fs::read(rd.join(format!("resource-{}.bin", m.res(i))))?;
        Ok(img::adjust(img::decode(&b)?, &m.js.layers[i]))
    };
    let raw = |i: usize| -> Result<Vec<u8>> {
        Ok(std::fs::read(rd.join(format!("resource-{}.bin", m.res(i))))?)
    };

    if mode == Mode::Split {
        let sd = od.join(&plan.stem);
        std::fs::create_dir_all(&sd)?;
        let n = AtomicUsize::new(0);
        pool.install(|| plan.parts.par_iter().for_each(|&i| {
            if stop() { return; }
            let l = &m.js.layers[i];
            let stem = format!("{:04}_{}", l.layer_id, sanitize(&l.name));
            let ok = if flag {
                match load(i) {
                    Ok(im) => img::save_png(&im, &sd.join(format!("{}.png", stem)), c.compress).is_ok(),
                    Err(_) => false,
                }
            } else {
                raw(i).and_then(|b| img::save_raw(&b, &sd, &stem)).is_ok()
            };
            if ok { n.fetch_add(1, Ordering::Relaxed); pb.inc(1); }
        }));
        return Ok(n.load(Ordering::Relaxed));
    }

    if mode == Mode::Repair {
        let sd = od.join(&plan.stem);
        std::fs::create_dir_all(&sd)?;
        let cands = m.candidates();
        let mut tiles = Vec::new();
        let mut list = String::new();
        for (k, &i) in cands.iter().enumerate() {
            if stop() { break; }
            let l = &m.js.layers[i];
            let im = load(i)?;
            let mut cv = image::RgbaImage::new(w, h);
            img::put(&mut cv, &im, l.left, l.top, l.opacity);
            let nm = format!("cand{:02}_{}_{}", k, l.layer_id, sanitize(&l.name));
            img::save_png(&cv, &sd.join(format!("{}.png", nm)), c.compress)?;
            pb.inc(1);
            list.push_str(&format!("{}  {}  id={}  vis={}  资源#{}\n", k, l.name, l.layer_id, l.visible, m.res(i)));
            if flag {
                if let Some(&p) = plan.parts.first() {
                    let pl = &m.js.layers[p];
                    let mut c2 = cv.clone();
                    img::put(&mut c2, &load(p)?, pl.left, pl.top, pl.opacity);
                    img::save_png(&c2, &sd.join(format!("{}_+{}.png", nm, sanitize(&pl.name))), c.compress)?;
                }
            }
            tiles.push(cv);
        }
        if !tiles.is_empty() {
            img::save_png(&img::sheet(&tiles, 6, 200), &sd.join("sheet.png"), c.compress)?;
            std::fs::write(sd.join("list.txt"), list)?;
        }
        return Ok(tiles.len());
    }

        // 尺寸校验：声明 vs 资源真实尺寸
    let mut bad = 0usize;
    for i in m.usable() {
        if let Ok(bl) = std::fs::read(rd.join(format!("resource-{}.bin", m.res(i)))) {
            let (rw, rh) = img::real_size(&bl);
            if (rw, rh) != (m.js.layers[i].width, m.js.layers[i].height) { bad += 1; }
        }
    }
    if bad > 0 { pb.println(format!("⚠ {} 尺寸不符 {}/{} 层", plan.stem, bad, m.usable().len())); }

    let (bi, why) = choose_base(m, forced);
    let mut cv = image::RgbaImage::new(w, h);
    if let Some(b) = bi {
        let l = &m.js.layers[b];
        img::put(&mut cv, &load(b)?, l.left, l.top, l.opacity);
    }
    if mode == Mode::Base {
        img::save_png(&cv, &od.join(format!("{}_base.png", plan.stem)), c.compress)?;
        pb.inc(1);
        return Ok(1);
    }
    let parts: Vec<usize> = m.usable().into_iter()
        .filter(|&i| Some(i) != bi && (!c.skip_hidden || m.js.layers[i].visible != 0))
        .collect();
    if parts.is_empty() {
        img::save_png(&cv, &od.join(format!("{}.png", plan.stem)), c.compress)?;
        pb.inc(1);
        return Ok(1);
    }
    std::fs::create_dir_all(od)?;
    img::save_png(&cv, &od.join(format!("{}_base.png", plan.stem)), c.compress)?;
    pb.inc(1);
    let names: Vec<PathBuf> = {
        let mut u: HashSet<String> = HashSet::new();
        let mut v = Vec::new();
        for &i in &parts {
            let n = sanitize(&m.js.layers[i].name);
            let mut f = format!("{}_{}.png", plan.stem, n);
            let mut k = 2;
            while u.contains(&f) || od.join(&f).exists() { f = format!("{}_{}_{}.png", plan.stem, n, k); k += 1; }
            u.insert(f.clone());
            v.push(od.join(f));
        }
        v
    };
    let n = AtomicUsize::new(1);
    let cvr = &cv;
    pool.install(|| parts.par_iter().zip(names.par_iter()).for_each(|(&i, p)| {
        if stop() { return; }
        let l = &m.js.layers[i];
        let im = match load(i) { Ok(x) => x, Err(_) => return };
        let mut c2 = cvr.clone();
        img::put(&mut c2, &im, l.left, l.top, l.opacity);
        if img::save_png(&c2, p, c.compress).is_ok() { n.fetch_add(1, Ordering::Relaxed); pb.inc(1); }
    }));
    if !c.quiet { pb.println(format!("   └ {} 底图={} ({})", plan.stem,
        bi.map(|i| m.js.layers[i].name.clone()).unwrap_or("无".into()), why)); }
    Ok(n.load(Ordering::Relaxed))
}

fn cmd_info(inputs: &[String], as_json: bool, c: &Common) -> Result<()> {
    let bins = find_bins(c.bin_dir.as_deref())?;
    let cache = Cache::open()?;
    cache.sweep();
    let files = collect(inputs)?;
    let bmap = load_bmap(c);
    for f in &files {
        let m = dump_json(f, &bins, &cache, !c.no_cache)?;
        let stem = f.file_stem().unwrap().to_string_lossy().to_string();
        let forced = c.base.as_deref().or_else(|| bmap.get(&stem).map(|s| s.as_str()));
        let b = m.base(forced).or_else(|| m.base(None));
        if as_json {
            let cands: Vec<&Layer> = m.candidates().iter().map(|&i| &m.js.layers[i]).collect();
            println!("{}", serde_json::to_string(&serde_json::json!({
                "file": f, "width": m.js.width, "height": m.js.height,
                "base": b.map(|i| &m.js.layers[i]),
                "confident": b.map(|i| m.confident(i)),
                "candidates": cands, "layers": m.js.layers, "resmap": m.resmap,
            }))?);
            continue;
        }
        println!("== {}  {}x{}  层={} 资源={}", stem, m.js.width, m.js.height, m.js.layers.len(), m.resmap.len());
        match b {
            Some(i) => println!("   底图 → {} (id={})  置信={}", m.js.layers[i].name, m.js.layers[i].layer_id,
                if m.confident(i) { "高（资源号最大）" } else { "待审（建议 repair）" }),
            None => println!("   底图 → 无"),
        }
        println!("   {:>3} {:<5} {:>6} {:>10} {:>9} {:>4} {:>4} {:>4}",
                 "idx", "name", "id", "尺寸", "位置", "op", "vis", "res");
        for (i, l) in m.js.layers.iter().enumerate() {
            let mark = if Some(i) == b { "*" } else { " " };
            println!(" {} {:>3} {:<5} {:>6} {:>10} {:>9} {:>4} {:>4} {:>4}",
                     mark, i, l.name, l.layer_id,
                     format!("{}x{}", l.width, l.height),
                     format!("{},{}", l.left, l.top), l.opacity, l.visible,
                     m.resmap.get(&l.layer_id).map(|x| x.to_string()).unwrap_or("-".into()));
        }
    }
    cache.sweep();
    Ok(())
}

fn cmd_verify(inputs: &[String], reference: &Path, c: &Common) -> Result<()> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let hash = |b: &[u8]| { let mut x = DefaultHasher::new(); b.hash(&mut x); x.finish() };
    let mut refset = HashSet::new();
    for e in walkdir::WalkDir::new(reference).into_iter().filter_map(|e| e.ok()) {
        if e.file_type().is_file() {
            if let Ok(b) = std::fs::read(e.path()) { refset.insert(hash(&b)); }
        }
    }
    println!("参考图 {} 个唯一内容", refset.len());
    let bins = find_bins(c.bin_dir.as_deref())?;
    let cache = Cache::open()?;
    cache.sweep();
    let files = collect(inputs)?;
    let (mut tot, mut miss) = (0, 0);
    for f in &files {
        let m = dump_json(f, &bins, &cache, !c.no_cache)?;
        let rd = cache.tmp_dir("verify")?;
        extract(f, &bins, &rd)?;
        let mut bad = Vec::new();
        for i in m.usable() {
            let b = std::fs::read(rd.join(format!("resource-{}.bin", m.res(i))))?;
            tot += 1;
            if !refset.contains(&hash(&b)) { miss += 1; bad.push(m.js.layers[i].name.clone()); }
        }
        let _ = std::fs::remove_dir_all(&rd);
        if !bad.is_empty() {
            println!("✗ {} 缺失 {:?}", f.file_stem().unwrap().to_string_lossy(), bad);
        }
    }
    cache.sweep();
    println!("—— {} 资源, {} 未在参考集中", tot, miss);
    Ok(())
}

fn cmd_see(inputs: &[String], out: Option<PathBuf>, c: &Common) -> Result<()> {
    let bins = find_bins(c.bin_dir.as_deref())?;
    let cache = Cache::open()?;
    cache.sweep();
    let files = collect(inputs)?;
    if files.is_empty() { bail!("没找到 PIMG 文件"); }
    let pb = bar(files.len() as u64, c.progress, "{spinner:.cyan} 解析 {pos}/{len}");
    let mut models = Vec::with_capacity(files.len());
    for f in &files {
        models.push(dump_json(f, &bins, &cache, !c.no_cache)?);
        pb.inc(1);
    }
    pb.finish_and_clear();
    let mut bmap = load_bmap(c);
    let r = see::run(&files, &bins, &cache, &models, out, c.compress, &mut bmap);
    cache.sweep();
    r
}