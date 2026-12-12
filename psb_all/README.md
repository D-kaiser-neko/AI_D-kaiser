# psb_all — PSB 字符串表导出工具（Rust 版）

Python 原版（`py_reference/psb_all.py`）的 Rust 移植，**零第三方依赖**，单文件即可编译，
专为 **Termux（Android）** 等环境设计。行为与 Python 版逐项对齐（90 项交叉验证全部通过）。

## Termux 安装与构建

```bash
pkg update
pkg install rust

# 方式一（推荐）：单文件直接编译，不需要 cargo、不需要联网拉 crate
rustc -O src/main.rs -o psb_all

# 方式二：cargo（产物在 target/release/psb_all）
cargo build --release
```

> 访问手机存储先执行 `termux-setup-storage`，
> 然后 `cd ~/storage/shared/Download/游戏目录` 之类的路径即可。

## 用法

```bash
./psb_all *                          # 当前目录所有 PSB → 原名称.txt
./psb_all *.txt.scn                  # ky02_1.txt.scn → ky02_1.txt
./psb_all '**/*.scn' --outdir out    # 引号内 ** 递归通配由程序自行展开
./psb_all a.scn --stdout | head -20  # 管道模式（下游关闭时静默退出，不报 BrokenPipe）
./psb_all a.scn --jp --index         # 只要日文/中文行，并带 4 位索引
./psb_all a.scn -o result.txt        # 单文件自定义输出名
```

| 选项 | 说明 |
|---|---|
| `-o, --output` | 仅单文件时指定输出名 |
| `--outdir` | 输出目录，默认当前目录 |
| `--stdout` | 输出到终端/管道，不写文件 |
| `--index` | 每行前加字符串索引（`0000\t文本`） |
| `--jp` | 只输出含日文/中文的字符串 |
| `--keep-empty` | 保留空字符串 |
| `--escape-newlines` | 字符串内部换行写成 `\n` |

## 行为说明（与 Python 版一致）

- 命名：`ky02_1.txt.scn → ky02_1.txt`；`xxx.scn → xxx.txt`；其他 → `原名.txt`
- 输入本身叫 `xxx.txt` 时输出改为 `xxx.txt.txt`，防止覆盖输入
- 通配符无匹配时按字面路径处理；隐藏文件（`.` 开头）不参与通配
- 解析 v2 布局（header `h[2]`=偏移表、`h[3]`=字符串数据），失败时兜底尝试其他偏移组合
- 非法 UTF-8 按 U+FFFD 替换；退出码：0 正常 / 1 无 PSB 或 -o 多文件 / 2 参数错误
- 与 Python 的细微差别：glob 结果排序输出（确定性）；不支持 argparse 的长选项缩写

## 测试

```bash
cargo test                   # 内置单元测试
python3 tests/crosscheck.py  # 交叉验证（需联网：Rust Playground 编译执行 Rust 版，
                             # 本地跑 Python 原版，对比 90 项行为）
```

## 目录

```
src/main.rs              Rust 源码（零依赖，rustc 1.41+ / edition 2018）
py_reference/psb_all.py  Python 原版（行为基准）
tests/crosscheck.py      自动化交叉验证脚本
```
