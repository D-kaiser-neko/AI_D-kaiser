#!/usr/bin/env python3
"""交叉验证：Rust 移植版(经 Rust Playground 编译执行) vs Python 原版。"""
import base64, binascii, importlib.util, io, json, os, shutil, struct, subprocess, sys, tempfile
from argparse import Namespace

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = "/tmp/psbx"
os.makedirs(WORK, exist_ok=True)

def make_psb(strings, cw_code=None, ew=None, bound=None, trailing=b"", offs_override=None):
    blobs = [s.encode("utf-8") if isinstance(s, str) else s for s in strings]
    data = b"".join(b + b"\0" for b in blobs)
    offs, cur = [], 0
    for b in blobs:
        offs.append(cur); cur += len(b) + 1
    if offs_override is not None: offs = offs_override
    if ew is None:
        m = max(offs + [0]); ew = 1 if m < 256 else (2 if m < 65536 else 3)
    n = len(offs)
    if cw_code is None: cw_code = 0x0d if n < 256 else 0x0e
    cw = {0x0d:1, 0x0e:2, 0x0f:3, 0x10:4}[cw_code]
    tab = bytes([cw_code]) + n.to_bytes(cw,"little") + bytes([0x0c+ew]) + b"".join(o.to_bytes(ew,"little") for o in offs)
    tab_pos = 40; data_pos = tab_pos + len(tab)
    h = [0]*8; h[2] = tab_pos; h[3] = data_pos
    if bound is not None: h[4] = data_pos + bound
    return b"PSB\0" + struct.pack("<HH",2,0) + struct.pack("<8I",*h) + tab + data + trailing

TREE = {
    "ky02_1.txt.scn": make_psb(["", "こんにちは", "世界線", "line1\nline2", "a\r\nb\rc",
                                "ascii only", b"\xffbad", b"trunc\xe3\x81", "全角ＡＢ", ""]),
    "big.scn": make_psb([f"s{i:04d}_テスト" for i in range(300)]),
    "bound.scn": make_psb(["abc","def"], bound=8, trailing=b"GARBAGE!"*20),
    "edge.scn": make_psb(["AB"], offs_override=[0,3]),
    "fail.scn": make_psb([]),
    "x.txt": make_psb(["collision"]),
    "note.txt": b"just text, not PSB",
    "sub/a.txt.scn": make_psb(["sub_a"]),
    "sub/deep/b.scn": make_psb(["sub_b"]),
    ".hid.scn": make_psb(["hidden"]),
    "weird[1].scn": make_psb(["bracket"]),
    "weird1.scn": make_psb(["digit"]),
}
def write_tree(d):
    for n, b in TREE.items():
        p = os.path.join(d, n)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "wb").write(b)

def esc(s):
    return s.replace("\\","\\\\").replace("\n","\\n").replace("\r","\\r").replace("\t","\\t")
def fnv(s):
    h = 14695981039346656037
    for b in s.encode("utf-8"):
        h = ((h ^ b) * 1099511628211) & 0xFFFFFFFFFFFFFFFF
    return h

HARNESS = r"""
fn hex(d: &[u8]) -> String { let mut s = String::new(); for b in d { s.push_str(&format!("{:02x}", b)); } s }
fn fnv(s: &str) -> u64 { let mut h: u64 = 14695981039346656037; for b in s.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(1099511628211); } h }
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t") }
fn reset() {
    let b = std::env::temp_dir().join("psbtest");
    let _ = fs::remove_dir_all(&b);
    fs::create_dir_all(&b).unwrap();
    env::set_current_dir(&b).unwrap();
    for (n, d) in FILES {
        let p = Path::new(n);
        if let Some(par) = p.parent() { if !par.as_os_str().is_empty() { let _ = fs::create_dir_all(par); } }
        fs::write(p, d).unwrap();
    }
}
fn dump_tree(tag: &str) {
    let mut names: Vec<String> = glob_expand("**").into_iter()
        .filter(|n| !n.is_empty() && Path::new(n).is_file()).collect();
    names.sort();
    let orig: HashSet<&str> = FILES.iter().map(|(n, _)| *n).collect();
    for n in names {
        if orig.contains(n.as_str()) { continue; }
        println!("TREE\t{}\t{}\t{}", tag, n, hex(&fs::read(&n).unwrap()));
    }
}
fn main() {
    reset();
    for n in ["ky02_1.txt.scn","big.scn","bound.scn","edge.scn","fail.scn","x.txt"].iter() {
        match extract_strings(n) {
            Ok(v) => {
                if *n == "big.scn" { println!("EXTRACT\t{}\tOK\tcount={}\thash={:016x}\tfirst={}\tlast={}", n, v.len(), fnv(&v.join("\u{1e}")), v[0], v[v.len()-1]); }
                else { println!("EXTRACT\t{}\tOK\t{}", n, esc(&v.join("\u{1e}"))); }
            }
            Err(e) => println!("EXTRACT\t{}\tERR\t{}", n, e),
        }
    }
    let basic = extract_strings("ky02_1.txt.scn").unwrap();
    let combos: Vec<(&str, Vec<&str>)> = vec![
        ("plain", vec![]), ("index", vec!["--index"]), ("jp", vec!["--jp"]),
        ("keep", vec!["--keep-empty"]), ("esc", vec!["--escape-newlines"]),
        ("all", vec!["--index","--jp","--keep-empty","--escape-newlines"])];
    for (tag, flags) in combos {
        let mut argv: Vec<String> = flags.iter().map(|s| s.to_string()).collect();
        argv.push("x".to_string());
        if let ParseOutcome::Ok(a) = parse_args_from(&argv) {
            let mut lines: Vec<String> = Vec::new();
            for_each_line(&basic, &a, |l| { lines.push(l); Ok(()) }).unwrap();
            println!("LINES\t{}\t{}", tag, esc(&lines.join("\u{1e}")));
        }
    }
    let big = extract_strings("big.scn").unwrap();
    if let ParseOutcome::Ok(a) = parse_args_from(&["--index".to_string(), "x".to_string()]) {
        let mut lines: Vec<String> = Vec::new();
        for_each_line(&big, &a, |l| { lines.push(l); Ok(()) }).unwrap();
        println!("LINES\tbig_index\tcount={}\thash={:016x}", lines.len(), fnv(&lines.join("\u{1e}")));
    }
    for p in ["x/ky02_1.txt.scn","a.scn","a.bin",".hidden","noext","UPPER.TXT.SCN","a.b.c"].iter() {
        println!("OUTNAME\t{}\t{}", p, default_out_name(p));
    }
    for pat in ["*.scn","*.txt.scn","**/*.scn","sub/*","?.scn","[wx]*.txt","weird[1].scn","weird[[]1].scn","**","sub/","sub/**","./**","nomatch*"].iter() {
        println!("GLOB\t{}\t{}", pat, esc(&glob_expand(pat).join("\u{1e}")));
    }
    let battery: Vec<Vec<&str>> = vec![
        vec![], vec!["-h"], vec!["a"], vec!["a","b"], vec!["--stdout","a"],
        vec!["--index","--jp","--keep-empty","--escape-newlines","a"],
        vec!["-o","out.txt","a"], vec!["-oout.txt","a"], vec!["--output=out.txt","a"],
        vec!["--outdir","d","a"], vec!["--outdir=d","a"], vec!["--","-weird"],
        vec!["-o"], vec!["--outdir"], vec!["--jp=1","a"], vec!["--bogus","a"],
        vec!["-x","a"], vec!["a","--index"], vec!["-o","-5","a"]];
    for (idx, argv) in battery.iter().enumerate() {
        let av: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        match parse_args_from(&av) {
            ParseOutcome::Help => println!("PARSE\t{}\tHELP", idx),
            ParseOutcome::Error(_) => println!("PARSE\t{}\tERROR", idx),
            ParseOutcome::Ok(a) => println!("PARSE\t{}\tOK\t{}\t{}\t{}\t{}{}{}{}", idx,
                a.paths.join(","), a.output.unwrap_or("-".to_string()), a.outdir,
                if a.stdout_mode {"S"} else {"-"}, if a.index {"I"} else {"-"},
                if a.jp {"J"} else {"-"}, if a.keep_empty {"K"} else {"-"}),
        }
    }
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("R1", vec!["ky02_1.txt.scn"]),
        ("R2", vec!["*.txt.scn"]),
        ("R3", vec!["**/*.scn","--outdir","out"]),
        ("R4", vec!["x.txt"]),
        ("R5", vec!["ky02_1.txt.scn","big.scn","-o","single.txt"]),
        ("R6", vec!["ky02_1.txt.scn","-o","deep/dir/custom.txt"]),
        ("R7", vec!["note.txt"]),
        ("R8", vec!["fail.scn"]),
        ("R9", vec!["ky02_1.txt.scn","--stdout","--index","--escape-newlines"]),
        ("R10", vec!["big.scn","--stdout","--jp","--keep-empty"]),
        ("R11", vec!["--outdir","o2","--jp","--index","--keep-empty","--escape-newlines","*.scn"]),
        ("R12", vec!["sub/a.txt.scn","sub/deep/b.scn","--outdir","out2"])];
    for (tag, argv) in cases {
        reset();
        let av: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        if let ParseOutcome::Ok(a) = parse_args_from(&av) {
            eprintln!("CASE_BEGIN\t{}", tag);
            println!("CASE_BEGIN\t{}", tag);
            let rc = run(&a);
            println!("CASE_END\t{}\t{}", tag, rc);
            eprintln!("CASE_END\t{}\t{}", tag, rc);
            dump_tree(tag);
        }
    }
    println!("HARNESS_DONE");
}
"""

def build_code():
    src = open(os.path.join(ROOT, "src", "main.rs"), encoding="utf-8").read()
    src = src.replace("\nfn main() {", "\n#[allow(dead_code)]\nfn cli_main() {")
    files_rs = "const FILES: &[(&str, &[u8])] = &[\n" + ",\n".join(
        '    ("{}", &[{}])'.format(n, ",".join(str(b) for b in d)) for n, d in TREE.items()) + "\n];\n"
    return src + "\n" + files_rs + HARNESS

CASES = [
    ("R1", ["ky02_1.txt.scn"]), ("R2", ["*.txt.scn"]),
    ("R3", ["**/*.scn","--outdir","out"]), ("R4", ["x.txt"]),
    ("R5", ["ky02_1.txt.scn","big.scn","-o","single.txt"]),
    ("R6", ["ky02_1.txt.scn","-o","deep/dir/custom.txt"]),
    ("R7", ["note.txt"]), ("R8", ["fail.scn"]),
    ("R9", ["ky02_1.txt.scn","--stdout","--index","--escape-newlines"]),
    ("R10", ["big.scn","--stdout","--jp","--keep-empty"]),
    ("R11", ["--outdir","o2","--jp","--index","--keep-empty","--escape-newlines","*.scn"]),
    ("R12", ["sub/a.txt.scn","sub/deep/b.scn","--outdir","out2"]),
]
BATTERY = [
    [], ["-h"], ["a"], ["a","b"], ["--stdout","a"],
    ["--index","--jp","--keep-empty","--escape-newlines","a"],
    ["-o","out.txt","a"], ["-oout.txt","a"], ["--output=out.txt","a"],
    ["--outdir","d","a"], ["--outdir=d","a"], ["--","-weird"],
    ["-o"], ["--outdir"], ["--jp=1","a"], ["--bogus","a"],
    ["-x","a"], ["a","--index"], ["-o","-5","a"],
]

def main():
    code = build_code()
    print("harness bytes:", len(code))
    import requests
    r = requests.post("https://play.rust-lang.org/execute",
                      json={"channel":"stable","mode":"release","edition":"2018",
                            "crateType":"bin","tests":False,"code":code}, timeout=14)
    res = r.json()
    json.dump(res, open(WORK+"/pg_result.json","w"))
    if not res.get("success"):
        print("PLAYGROUND FAIL:", res.get("exitDetail"))
        errs = [l for l in res.get("stderr","").splitlines() if "error" in l.lower()]
        print("\n".join(errs[:25])); print(res.get("stderr","")[-800:]); sys.exit(1)
    print("playground ok, stdout bytes:", len(res["stdout"]))

    spec = importlib.util.spec_from_file_location("psbref", os.path.join(ROOT,"py_reference","psb_all.py"))
    ref = importlib.util.module_from_spec(spec); spec.loader.exec_module(ref)
    import glob as pglob

    out, err = res["stdout"], res["stderr"]
    EXTRACT, LINES, OUTNAME, GLOB, PARSE, RC, TREEOUT, SOUT, SERR = {}, {}, {}, {}, {}, {}, {}, {}, {}
    cur = None
    for ln in out.split("\n"):
        if ln.startswith("CASE_BEGIN\t"): cur = ln.split("\t")[1]; SOUT[cur] = []; continue
        if ln.startswith("CASE_END\t"): _, t, rc = ln.split("\t"); RC[t] = int(rc); cur = None; continue
        if ln.startswith("TREE\t"): _, t, n, hx = ln.split("\t"); TREEOUT.setdefault(t, {})[n] = hx; continue
        if cur is not None:
            if ln != "" or True: SOUT[cur].append(ln)
            continue
        if ln.startswith("EXTRACT\t"): p = ln.split("\t"); EXTRACT[p[1]] = "\t".join(p[2:]); continue
        if ln.startswith("LINES\t"): p = ln.split("\t"); LINES[p[1]] = "\t".join(p[2:]); continue
        if ln.startswith("OUTNAME\t"): p = ln.split("\t"); OUTNAME[p[1]] = p[2]; continue
        if ln.startswith("GLOB\t"): p = ln.split("\t"); GLOB[p[1]] = "\t".join(p[2:]); continue
        if ln.startswith("PARSE\t"): p = ln.split("\t"); PARSE[int(p[1])] = p[2]; continue
    cur = None
    for ln in err.split("\n"):
        if ln.startswith("CASE_BEGIN\t"): cur = ln.split("\t")[1]; SERR[cur] = []; continue
        if ln.startswith("CASE_END\t"): cur = None; continue
        if cur is not None: SERR[cur].append(ln)

    fails = []; total = 0
    def check(name, got, want):
        nonlocal total; total += 1
        if got != want:
            fails.append((name, repr(got)[:220], repr(want)[:220]))

    tdir = tempfile.mkdtemp(); write_tree(tdir)
    for n in ["ky02_1.txt.scn","big.scn","bound.scn","edge.scn","fail.scn","x.txt"]:
        try:
            v = ref.extract_strings(os.path.join(tdir, n))
            if n == "big.scn":
                want = "OK\tcount={}\thash={:016x}\tfirst={}\tlast={}".format(len(v), fnv("\x1e".join(v)), v[0], v[-1])
            else:
                want = "OK\t" + esc("\x1e".join(v))
        except Exception as e:
            want = "ERR\t" + str(e)
        check("EXTRACT "+n, EXTRACT.get(n), want)

    basic = ref.extract_strings(os.path.join(tdir,"ky02_1.txt.scn"))
    for tag, kw in [("plain",{}),("index",{"index":True}),("jp",{"jp":True}),
                    ("keep",{"keep_empty":True}),("esc",{"escape_newlines":True}),
                    ("all",{"index":True,"jp":True,"keep_empty":True,"escape_newlines":True})]:
        kd = dict(index=False, jp=False, keep_empty=False, escape_newlines=False); kd.update(kw)
        ns = Namespace(**kd)
        want = esc("\x1e".join(ref.iter_lines(basic, ns)))
        check("LINES "+tag, LINES.get(tag), want)
    big = ref.extract_strings(os.path.join(tdir,"big.scn"))
    ns = Namespace(index=True, jp=False, keep_empty=False, escape_newlines=False)
    bl = list(ref.iter_lines(big, ns))
    check("LINES big_index", LINES.get("big_index"), "count={}\thash={:016x}".format(len(bl), fnv("\x1e".join(bl))))

    for p in ["x/ky02_1.txt.scn","a.scn","a.bin",".hidden","noext","UPPER.TXT.SCN","a.b.c"]:
        check("OUTNAME "+p, OUTNAME.get(p), ref.default_out_name(p))

    cwd = os.getcwd(); os.chdir(tdir)
    for pat in ["*.scn","*.txt.scn","**/*.scn","sub/*","?.scn","[wx]*.txt","weird[1].scn","weird[[]1].scn","**","sub/","sub/**","./**","nomatch*"]:
        want = esc("\x1e".join(sorted(set(pglob.glob(pat, recursive=True)))))
        check("GLOB "+pat, GLOB.get(pat), want)
    os.chdir(cwd)

    empty = tempfile.mkdtemp()
    for i, argv in enumerate(BATTERY):
        p = subprocess.run([sys.executable, os.path.join(ROOT,"py_reference","psb_all.py")]+argv,
                           cwd=empty, capture_output=True, text=True)
        kind = "ERROR" if p.returncode == 2 else ("HELP" if p.returncode == 0 and p.stdout.startswith("usage:") else "OK")
        check("PARSE %d %s" % (i, " ".join(argv)), PARSE.get(i), kind)

    for tag, argv in CASES:
        d = tempfile.mkdtemp(); write_tree(d)
        p = subprocess.run([sys.executable, os.path.join(ROOT,"py_reference","psb_all.py")]+argv,
                           cwd=d, capture_output=True, text=True)
        check("RC "+tag, RC.get(tag), p.returncode)
        got_tree = TREEOUT.get(tag, {})
        want_tree = {}
        for root, _, fns in os.walk(d):
            for fn in fns:
                rel = os.path.relpath(os.path.join(root, fn), d)
                if rel in TREE: continue
                want_tree[rel] = binascii.hexlify(open(os.path.join(root, fn),"rb").read()).decode()
        check("TREE "+tag, got_tree, want_tree)
        if "--stdout" in argv:
            got_so = "\n".join(SOUT.get(tag, []))
            if got_so.endswith("\n"): pass
            check("STDOUT "+tag, got_so.rstrip("\n"), p.stdout.rstrip("\n"))
        check("STDERR "+tag, sorted(SERR.get(tag, [])), sorted(p.stderr.splitlines()))

    print("总检查项:", total, "| 失败:", len(fails))
    for name, got, want in fails[:15]:
        print("FAIL:", name, "\n  rust:", got, "\n  py  :", want)
    json.dump({"total": total, "fails": fails}, open(WORK+"/report.json","w"))
    shutil.rmtree(tdir, ignore_errors=True); shutil.rmtree(empty, ignore_errors=True)

if __name__ == "__main__":
    main()
