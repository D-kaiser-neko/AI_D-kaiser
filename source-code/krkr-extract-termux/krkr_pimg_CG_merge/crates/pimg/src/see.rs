use crate::img::{adjust, decode, put, save_png};
use crate::psb::{extract, sanitize, Bins, Cache, Model};
use anyhow::{bail, Result};
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{self, ClearType},
};
use image::{DynamicImage, RgbaImage};
use std::collections::HashMap;
use std::io::{stdout, Write};
use std::path::{Path, PathBuf};

struct Loaded {
    path: PathBuf,
    stem: String,
    model: Model,
    rd: PathBuf,
    cands: Vec<usize>,
    ci: usize,
    parts: Vec<usize>,
    pi: usize,
    imgs: HashMap<usize, RgbaImage>,
}

impl Drop for Loaded {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.rd); }
}

impl Loaded {
    fn open(p: &Path, bins: &Bins, cache: &Cache, model: Model) -> Result<Self> {
        let mut cands = model.candidates();
        if cands.is_empty() { cands = model.usable(); }
        if cands.is_empty() { bail!("没有可用图层"); }
        let bi = model.base(None).unwrap_or(cands[0]);
        let ci = cands.iter().position(|&i| i == bi).unwrap_or(0);
        let rd = cache.tmp_dir("see")?;
        if let Err(e) = extract(p, bins, &rd) {
            let _ = std::fs::remove_dir_all(&rd);
            return Err(e);
        }
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "pimg".into());
        let mut s = Self { path: p.to_path_buf(), stem, model, rd, cands, ci,
                           parts: Vec::new(), pi: 0, imgs: HashMap::new() };
        s.refresh_parts();
        Ok(s)
    }

    fn base(&self) -> usize { self.cands.get(self.ci).copied().unwrap_or(self.cands[0]) }

    fn refresh_parts(&mut self) {
        let b = self.base();
        self.parts = self.model.usable().into_iter().filter(|&i| i != b).collect();
        if self.pi > self.parts.len() { self.pi = 0; }
    }

    fn img(&mut self, i: usize) -> Result<RgbaImage> {
        if let Some(im) = self.imgs.get(&i) { return Ok(im.clone()); }
        let ri = self.model.res(i);
        let bytes = std::fs::read(self.rd.join(format!("resource-{}.bin", ri)))?;
        let im = adjust(decode(&bytes)?, &self.model.js.layers[i]);
        if self.imgs.len() > 32 { let b = self.base(); self.imgs.retain(|&k, _| k == b); }
        self.imgs.insert(i, im.clone());
        Ok(im)
    }

    fn compose(&mut self) -> Result<RgbaImage> {
        let mut cv = RgbaImage::new(self.model.js.width, self.model.js.height);
        let b = self.base();
        let l = self.model.js.layers[b].clone();
        let im = self.img(b)?;
        put(&mut cv, &im, l.left, l.top, l.opacity);
        if self.pi > 0 {
            if let Some(&p) = self.parts.get(self.pi - 1) {
                let pl = self.model.js.layers[p].clone();
                let pim = self.img(p)?;
                put(&mut cv, &pim, pl.left, pl.top, pl.opacity);
            }
        }
        Ok(cv)
    }
}

pub fn run(files: &[PathBuf], bins: &Bins, cache: &Cache, models: &[Model],
           out: Option<PathBuf>, compress: u8, bmap: &mut HashMap<String, String>) -> Result<()> {
    if files.is_empty() || models.len() != files.len() { bail!("文件/模型数量不匹配"); }
    let (cols, rows) = terminal::size()?;
    if rows < 14 { bail!("终端高度 <14 行，无法预览"); }

    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mut o = stdout();
        let _ = execute!(o, cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
        prev(info);
    }));

    let mut fi = 0usize;
    let mut cur: Option<Loaded> = None;
    let mut status = String::new();
    let mut show_info = false;
    let mut o = stdout();
    terminal::enable_raw_mode()?;
    execute!(o, terminal::EnterAlternateScreen, cursor::Hide)?;

    let res = (|| -> Result<()> {
        loop {
            if crate::stop() { break; }
            if cur.as_ref().map(|c| c.path != files[fi]).unwrap_or(true) {
                cur = None;
                execute!(o, cursor::MoveTo(0, 0), terminal::Clear(ClearType::All))?;
                let n = files[fi].file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                print!(" 加载 {} …\r", n);
                o.flush()?;
                let mut l = Loaded::open(&files[fi], bins, cache, models[fi].clone())?;
                if let Some(n) = bmap.get(&l.stem) {
                    if let Some(i) = l.model.base(Some(n)) {
                        if let Some(p) = l.cands.iter().position(|&x| x == i) {
                            l.ci = p;
                            l.refresh_parts();
                        }
                    }
                }
                cur = Some(l);
            }
            let c = cur.as_mut().unwrap();
            let cv = c.compose()?;
            let bi = c.base();
            let bl = c.model.js.layers[bi].clone();
            let pl = if c.pi > 0 { c.parts.get(c.pi - 1).map(|&p| c.model.js.layers[p].clone()) } else { None };
            let conf = c.model.confident(bi);
            let nres = c.model.res(bi);
            let (ci, ncand, pi, nparts) = (c.ci, c.cands.len(), c.pi, c.parts.len());

            execute!(o, cursor::MoveTo(0, 0), terminal::Clear(ClearType::All))?;
            print!(" [{}/{}] {}  底图 {}/{} {}({})  遮罩 {}/{}\r",
                   fi + 1, files.len(), c.stem, ci + 1, ncand, bl.name, bl.layer_id, pi, nparts);
            o.flush()?;
            let vc = viuer::Config {
                width: Some(cols as u32),
                height: Some(rows.saturating_sub(6).max(5) as u32),
                absolute_offset: true, x: 0, y: 2, transparent: true,
                ..Default::default()
            };
            let _ = viuer::print(&DynamicImage::ImageRgba8(cv.clone()), &vc);
            execute!(o, cursor::MoveTo(0, rows - 4), terminal::Clear(ClearType::FromCursorDown))?;
            if show_info {
                println!(" {}x{} @({},{}) op{} vis{} 资源#{} 置信{}\r",
                         bl.width, bl.height, bl.left, bl.top, bl.opacity, bl.visible, nres,
                         if conf { "高" } else { "待审" });
                match &pl {
                    Some(p) => println!(" 遮罩 {} {}x{} @({},{})\r", p.name, p.width, p.height, p.left, p.top),
                    None => println!(" 仅底图\r"),
                }
            } else if !status.is_empty() { println!(" {}\r", status); } else { println!("\r"); }
            println!(" ←→ 文件  ↑↓ 遮罩  Tab 底图  b 锁定  i 信息  Enter 导出  q 退出\r");
            o.flush()?;
            status.clear();

            match event::read()? {
                Event::Key(k) => match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break,
                    KeyCode::Left => { if fi > 0 { fi -= 1; } }
                    KeyCode::Right => { if fi + 1 < files.len() { fi += 1; } }
                    KeyCode::Up => { if c.pi > 0 { c.pi -= 1; } }
                    KeyCode::Down => { if c.pi < c.parts.len() { c.pi += 1; } }
                    KeyCode::Tab | KeyCode::BackTab => {
                        if !c.cands.is_empty() {
                            c.ci = (c.ci + 1) % c.cands.len();
                            c.pi = 0;
                            c.refresh_parts();
                        }
                    }
                    KeyCode::Char('i') => show_info = !show_info,
                    KeyCode::Char('b') => {
                        bmap.insert(c.stem.clone(), bl.name.clone());
                        let p = Path::new("pimg_bases.json");
                        match serde_json::to_string_pretty(bmap) {
                            Ok(s) => match std::fs::write(p, s) {
                                Ok(_) => status = format!("✓ 锁定 {} → {}（{}）", c.stem, bl.name, p.display()),
                                Err(e) => status = format!("✗ 写入失败: {}", e),
                            },
                            Err(e) => status = format!("✗ 序列化失败: {}", e),
                        }
                    }
                    KeyCode::Enter => {
                        let od = out.clone().unwrap_or_else(|| PathBuf::from("pimg_see"));
                        std::fs::create_dir_all(&od)?;
                        let bn = format!("{}_{}", c.stem, sanitize(&bl.name));
                        let name = match &pl {
                            Some(p) => format!("{}_+{}", bn, sanitize(&p.name)),
                            None => bn,
                        };
                        let mut p = od.join(format!("{}.png", name));
                        let mut k = 2;
                        while p.exists() { p = od.join(format!("{}_{}.png", name, k)); k += 1; }
                        save_png(&cv, &p, compress)?;
                        status = format!("✓ {}", p.display());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(())
    })();

    let _ = execute!(o, cursor::Show, terminal::LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
    res
}