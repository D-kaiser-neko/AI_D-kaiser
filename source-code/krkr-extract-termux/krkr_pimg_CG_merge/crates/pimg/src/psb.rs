use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

fn d255() -> u8 { 255 }
fn d1() -> i32 { 1 }

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Layer {
    pub layer_id: i64,
    #[serde(default)] pub name: String,
    #[serde(default)] pub left: i32,
    #[serde(default)] pub top: i32,
    #[serde(default)] pub width: u32,
    #[serde(default)] pub height: u32,
    #[serde(default = "d255")] pub opacity: u8,
    #[serde(default = "d1")] pub visible: i32,
    #[serde(default)] pub layer_type: i32,
    #[serde(default, rename = "type")] pub kind: i32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct PsbJson {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<Layer>,
    #[serde(flatten)] pub rest: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub js: PsbJson,
    pub resmap: HashMap<i64, usize>,
}

impl Model {
    pub fn new(mut js: PsbJson) -> Self {
        for l in &mut js.layers { l.name = l.name.trim().to_string(); }
        let mut resmap = HashMap::new();
        for (k, v) in &js.rest {
            let id = match k.trim().strip_suffix(".tlg").and_then(|s| s.trim().parse::<i64>().ok()) {
                Some(x) => x, None => continue,
            };
            let s = match v.as_str() { Some(s) => s.trim(), None => continue };
            if let Some(ri) = s.strip_prefix("#resource#").and_then(|s| s.trim().parse::<usize>().ok()) {
                resmap.insert(id, ri);
            }
        }
        Self { js, resmap }
    }
    pub fn usable(&self) -> Vec<usize> {
        (0..self.js.layers.len())
            .filter(|&i| self.resmap.contains_key(&self.js.layers[i].layer_id)).collect()
    }
    pub fn res(&self, i: usize) -> usize { self.resmap[&self.js.layers[i].layer_id] }
    pub fn full(&self, i: usize) -> bool {
        let l = &self.js.layers[i];
        l.width == self.js.width && l.height == self.js.height && l.left == 0 && l.top == 0
    }
    /// 底图 = layer_id 最小者（= layers 数组末位 = z-order 最底层）。与 visible 无关。
    pub fn base(&self, forced: Option<&str>) -> Option<usize> {
        let u = self.usable();
        if let Some(f) = forced {
            if let Some(i) = u.iter().copied().find(|&i| self.js.layers[i].name.eq_ignore_ascii_case(f)) {
                return Some(i);
            }
            if let Ok(id) = f.parse::<i64>() {
                if let Some(i) = u.iter().copied().find(|&i| self.js.layers[i].layer_id == id) {
                    return Some(i);
                }
            }
            return None;
        }
        u.into_iter().min_by_key(|&i| self.js.layers[i].layer_id)
    }
    /// 第二信号：底图资源号应为最大（导出器最后写底图）
    pub fn confident(&self, b: usize) -> bool {
        self.usable().iter().map(|&i| self.res(i)).max() == Some(self.res(b))
    }
    pub fn candidates(&self) -> Vec<usize> {
        let u = self.usable();
        let mut v: Vec<usize> = u.iter().copied().filter(|&i| self.full(i)).collect();
        if v.is_empty() {
            let a = self.js.width as u64 * self.js.height as u64;
            v = u.into_iter().filter(|&i| {
                let l = &self.js.layers[i];
                l.width as u64 * l.height as u64 * 2 >= a
            }).collect();
        }
        v.sort_by_key(|&i| self.js.layers[i].layer_id);
        v
    }
}

pub struct Bins { pub dump: PathBuf, pub resources: PathBuf }

fn which(n: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")
        .and_then(|ps| std::env::split_paths(&ps).map(|p| p.join(n)).find(|p| p.is_file()))
}

pub fn find_bins(cli: Option<&Path>) -> Result<Bins> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(d) = cli { c.push(d.to_path_buf()); }
    if let Some(d) = std::env::var_os("PIMG_BIN_DIR") { c.push(PathBuf::from(d)); }
    if let Ok(e) = std::env::current_exe() {
        if let Some(p) = e.parent() { c.push(p.join("bin")); c.push(p.to_path_buf()); }
    }
    if let Some(h) = std::env::var_os("HOME") {
        let h = PathBuf::from(h);
        c.push(h.join("bin"));
        c.push(h.join(".local/bin"));
        c.push(h.join("amadeus-emote-loader/target/release"));
    }
    if let Some(p) = std::env::var_os("PREFIX") { c.push(PathBuf::from(p).join("bin")); }
    for d in &c {
        let a = d.join("psb-dump");
        let b = d.join("psb-resources");
        if a.is_file() && b.is_file() { return Ok(Bins { dump: a, resources: b }); }
    }
    if let (Some(a), Some(b)) = (which("psb-dump"), which("psb-resources")) {
        return Ok(Bins { dump: a, resources: b });
    }
    bail!("找不到 psb-dump / psb-resources，用 --bin-dir 指定或放入 PATH（pimg doctor 自检）")
}

pub struct Cache { pub root: PathBuf, pub json: PathBuf, pub tmp: PathBuf }

fn stamp(p: &Path) -> (u64, u64) {
    match std::fs::metadata(p) {
        Ok(m) => (m.len(), m.modified().ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs()).unwrap_or(0)),
        Err(_) => (0, 0),
    }
}

impl Cache {
    pub fn open() -> Result<Self> {
        let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .ok_or_else(|| anyhow!("无法确定缓存目录，请设置 HOME"))?;
        let root = base.join("pimg");
        let c = Self { json: root.join("json"), tmp: root.join("tmp"), root };
        std::fs::create_dir_all(&c.json)?;
        std::fs::create_dir_all(&c.tmp)?;
        Ok(c)
    }
    pub fn sweep(&self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
        let _ = std::fs::create_dir_all(&self.tmp);
    }
    pub fn key(&self, pimg: &Path, dump: &Path) -> String {
        let mut h = DefaultHasher::new();
        pimg.to_string_lossy().hash(&mut h);
        stamp(pimg).hash(&mut h);
        stamp(dump).hash(&mut h);
        format!("{:016x}", h.finish())
    }
    pub fn tmp_dir(&self, tag: &str) -> Result<PathBuf> {
        let mut h = DefaultHasher::new();
        tag.hash(&mut h);
        std::process::id().hash(&mut h);
        std::time::SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos().hash(&mut h);
        let d = self.tmp.join(format!("{:016x}", h.finish()));
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }
    pub fn size(&self) -> u64 {
        walkdir::WalkDir::new(&self.root).into_iter().filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
    }
}

pub fn dump_json(pimg: &Path, bins: &Bins, cache: &Cache, use_cache: bool) -> Result<Model> {
    let key = cache.key(pimg, &bins.dump);
    let jp = cache.json.join(format!("{}.json", key));
    let txt = if use_cache && jp.is_file() {
        std::fs::read_to_string(&jp)?
    } else {
        let tmp = cache.tmp_dir("dump")?;
        let out = tmp.join("d.json");
        let r = Command::new(&bins.dump).arg(pimg).arg(&out).output()
            .with_context(|| format!("psb-dump 启动: {}", pimg.display()))?;
        if !r.status.success() {
            let _ = std::fs::remove_dir_all(&tmp);
            bail!("psb-dump: {}", String::from_utf8_lossy(&r.stderr).trim());
        }
        let t = std::fs::read_to_string(&out)?;
        let _ = std::fs::remove_dir_all(&tmp);
        let stage = jp.with_extension("tmp");
        if std::fs::write(&stage, &t).is_ok() { let _ = std::fs::rename(&stage, &jp); }
        t
    };
    let js: PsbJson = serde_json::from_str(txt.trim_start_matches('\u{feff}'))
        .with_context(|| format!("JSON 解析 {}", pimg.display()))?;
    Ok(Model::new(js))
}

pub fn extract(pimg: &Path, bins: &Bins, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let r = Command::new(&bins.resources).arg(pimg).arg(dest).output()
        .context("psb-resources 启动失败")?;
    if !r.status.success() {
        bail!("psb-resources: {}", String::from_utf8_lossy(&r.stderr).trim());
    }
    Ok(())
}

pub fn is_pimg(p: &Path) -> bool {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open(p) {
        let mut b = [0u8; 4];
        return f.read_exact(&mut b).is_ok() && &b == b"PSB\0";
    }
    false
}

fn push_file(p: &Path, out: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>) {
    if p.is_file() && is_pimg(p) {
        if let Ok(c) = p.canonicalize() {
            if seen.insert(c.clone()) { out.push(c); }
        }
    }
}

fn walk_dir(d: &Path, out: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>) {
    for e in walkdir::WalkDir::new(d).into_iter().filter_map(|e| e.ok()) {
        push_file(e.path(), out, seen);
    }
}

pub fn collect(pats: &[String]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for pat in pats {
        let p = Path::new(pat);
        if p.is_dir() { walk_dir(p, &mut out, &mut seen); }
        else if p.is_file() { push_file(p, &mut out, &mut seen); }
        else {
            for m in glob::glob(pat).with_context(|| format!("glob {}", pat))? {
                if let Ok(q) = m {
                    if q.is_dir() { walk_dir(&q, &mut out, &mut seen); }
                    else { push_file(&q, &mut out, &mut seen); }
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn common_parent(ps: &[PathBuf]) -> PathBuf {
    if ps.is_empty() { return PathBuf::new(); }
    let mut c = ps[0].parent().unwrap_or(Path::new("")).to_path_buf();
    for p in &ps[1..] {
        while !p.starts_with(&c) { if !c.pop() { return PathBuf::new(); } }
    }
    c
}

pub fn sanitize(s: &str) -> String {
    if s.is_empty() { return "_".into(); }
    s.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}