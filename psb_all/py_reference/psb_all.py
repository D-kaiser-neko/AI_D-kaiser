#!/usr/bin/env python3
"""
PSB (M2 / E-mote) 字符串表导出工具
默认：逐文件输出「原名称.txt」
    ky02_1.txt.scn -> ky02_1.txt
支持：python psb_all.py *
"""

import os
import sys
import glob
import struct
import argparse
import re

JP = re.compile(r'[\u3040-\u30ff\u4e00-\u9fff\uff00-\uffef]')


# ---------------- 基础 ----------------

def u(d, p, n):
    return int.from_bytes(d[p:p + n], 'little')


def read_table(d, p, end):
    """
    PSB 偏移表:
      [count_width_code][count][entry_width_code][entries...]

    count_width_code: 0x0d=u8, 0x0e=u16, 0x0f=u24, 0x10=u32
    entry_width_code: 0x0c=0, 0x0d=1, 0x0e=2, 0x0f=3, 0x10=4
    """
    if p >= end:
        raise ValueError('table out of range')

    cw = d[p]
    p += 1

    if cw == 0x0d:
        count = d[p]
        p += 1
    elif cw == 0x0e:
        count = u(d, p, 2)
        p += 2
    elif cw == 0x0f:
        count = u(d, p, 3)
        p += 3
    elif cw == 0x10:
        count = u(d, p, 4)
        p += 4
    else:
        raise ValueError(f'bad count code: 0x{cw:02x}')

    if count > 500000:
        raise ValueError('table too large')

    if p >= end:
        raise ValueError('missing entry width')

    ew = d[p]
    p += 1
    width = ew - 0x0c

    if count == 0:
        return [], p

    if width <= 0 or width > 4:
        raise ValueError(f'bad entry width: 0x{ew:02x}')

    if p + count * width > end:
        raise ValueError('table too long')

    entries = [u(d, p + i * width, width) for i in range(count)]
    p += count * width
    return entries, p


# ---------------- 字符串表 ----------------

def try_string_table(d, tab, data, h):
    if not (0 < tab < data <= len(d)):
        return None

    try:
        offs, base = read_table(d, tab, data)
    except Exception:
        return None

    # 偏移表结束后应正好进入字符串数据区
    if base != data:
        return None

    if not offs:
        return None

    if offs[0] != 0:
        return None

    end = min([x for x in h if x > data] + [len(d)])
    size = end - data

    if any(off > size for off in offs):
        return None

    out = []
    for off in offs:
        p = data + off
        if p >= end:
            out.append('')
            continue

        e = d.find(b'\0', p, end)
        if e < 0:
            e = end

        out.append(d[p:e].decode('utf-8', errors='replace'))

    return out


def extract_strings(path):
    d = open(path, 'rb').read()

    if d[:4] != b'PSB\0':
        raise ValueError('not PSB')

    h = struct.unpack_from('<8I', d, 8)

    # 已确认的 v2 布局: h[2]=偏移表, h[3]=字符串数据
    candidates = [(h[2], h[3])]

    # 兜底：尝试 header 里其他偏移组合
    for tab in h:
        for data in h:
            if 0 < tab < data <= len(d):
                pair = (tab, data)
                if pair not in candidates:
                    candidates.append(pair)

    for tab, data in candidates:
        strings = try_string_table(d, tab, data, h)
        if strings is not None:
            return strings

    raise ValueError('string table not found')


# ---------------- 文件/通配符 ----------------

def expand_paths(args):
    out = []
    seen = set()

    for a in args:
        if any(ch in a for ch in '*?['):
            matches = glob.glob(a, recursive=True)
            if not matches:
                matches = [a]
        else:
            matches = [a]

        for p in matches:
            if p not in seen:
                seen.add(p)
                out.append(p)

    return out


def is_psb(path):
    try:
        with open(path, 'rb') as f:
            return f.read(4) == b'PSB\0'
    except OSError:
        return False


def default_out_name(path):
    name = os.path.basename(path)
    low = name.lower()

    # ky02_1.txt.scn -> ky02_1.txt
    if low.endswith('.txt.scn'):
        return name[:-8] + '.txt'

    # xxx.scn -> xxx.txt
    if low.endswith('.scn'):
        return name[:-4] + '.txt'

    # 其他 -> 原名.txt
    return os.path.splitext(name)[0] + '.txt'


# ---------------- 输出 ----------------

def iter_lines(strings, args):
    for i, s in enumerate(strings):
        if not s and not args.keep_empty:
            continue

        if args.jp and not JP.search(s):
            continue

        if args.escape_newlines:
            s = (s.replace('\r\n', '\\n')
                  .replace('\n', '\\n')
                  .replace('\r', '\\n'))

        if args.index:
            yield f'{i:04d}\t{s}'
        else:
            yield s


def main():
    ap = argparse.ArgumentParser(
        description='PSB 字符串表导出，默认输出 原名称.txt')
    ap.add_argument('paths', nargs='+',
                    help='文件或通配符，例如 * 或 *.txt.scn')

    ap.add_argument('-o', '--output', default=None,
                    help='仅单文件时指定输出名；默认原名称.txt')
    ap.add_argument('--outdir', default='.',
                    help='输出目录，默认当前目录')
    ap.add_argument('--stdout', action='store_true',
                    help='输出到终端/管道，不写文件')

    ap.add_argument('--index', action='store_true',
                    help='每行前加字符串索引')
    ap.add_argument('--jp', action='store_true',
                    help='只输出含日文/中文的字符串')
    ap.add_argument('--keep-empty', action='store_true',
                    help='保留空字符串')
    ap.add_argument('--escape-newlines', action='store_true',
                    help='把字符串内部换行写成 \\n，减少物理换行')

    args = ap.parse_args()

    paths = expand_paths(args.paths)
    files = [p for p in paths if os.path.isfile(p)]

    psb_files = []
    skipped = 0

    for p in files:
        if is_psb(p):
            psb_files.append(p)
        else:
            skipped += 1

    if not psb_files:
        print('没有找到 PSB 文件。', file=sys.stderr)
        sys.exit(1)

    # 管道模式
    if args.stdout:
        for p in psb_files:
            try:
                strings = extract_strings(p)
            except Exception as e:
                print(f'[跳过] {p}: {e}', file=sys.stderr)
                continue

            for line in iter_lines(strings, args):
                print(line)
        return

    os.makedirs(args.outdir, exist_ok=True)

    # 确定输出列表
    if args.output:
        if len(psb_files) != 1:
            print('-o 只支持单文件；多文件请用 --outdir。', file=sys.stderr)
            sys.exit(1)

        parent = os.path.dirname(args.output)
        if parent:
            os.makedirs(parent, exist_ok=True)

        outputs = [(psb_files[0], args.output)]
    else:
        outputs = []
        for p in psb_files:
            out = os.path.join(args.outdir, default_out_name(p))

            # 防止输入本身叫 xxx.txt 时覆盖原文件
            if os.path.abspath(out) == os.path.abspath(p):
                out = os.path.join(args.outdir,
                                   os.path.basename(p) + '.txt')

            outputs.append((p, out))

    ok = 0
    for p, out in outputs:
        try:
            strings = extract_strings(p)
        except Exception as e:
            print(f'[失败] {p}: {e}', file=sys.stderr)
            continue

        with open(out, 'w', encoding='utf-8') as f:
            for line in iter_lines(strings, args):
                f.write(line + '\n')

        ok += 1
        print(f'{p} -> {out}  ({len(strings)} 条)', file=sys.stderr)

    print(f'完成：成功 {ok}，跳过非 PSB {skipped}', file=sys.stderr)


if __name__ == '__main__':
    try:
        main()
    except BrokenPipeError:
        devnull = os.open(os.devnull, os.O_WRONLY)
        os.dup2(devnull, sys.stdout.fileno())
        sys.exit(0)
    except KeyboardInterrupt:
        sys.exit(130)
