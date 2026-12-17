# D-Kaiser Dev (`dk`)

Termux 环境下的模块化工具调度器。纯 Shell 实现，零编译，把几十个零散脚本/二进制工具统一到一条 `dk` 命令下。

- 仓库：<https://github.com/D-kaiser-neko/dk-dev>
- 文档：`docs/AI初始化提示.md`

```bash
dk list                       # 查看已注册工具与状态
dk binde -i archive.bin       # 按 id 调用
dk 解包 archive.bin           # 按别名调用（参数原样透传）
dk info krkr-pimg             # 查看单个工具详情
dk status                     # 检查依赖 / 索引 / 产物 / 仓库健康状态
```

---

## 特性

- **零编译**：纯 Bash 实现，`git clone` 即用
- **统一调度**：`dk <name> [args...]`，不 `chdir`，参数原样透传
- **单工具 / 工具集统一**：一个源码目录可以产出 1 个或多个独立工具
- **别名系统**：`dk binde` / `dk binde解包` / `dk 解包` 指向同一工具
- **动态索引**：`dk index` 扫描 `source-code/*/module.json`，生成 `modules.json`
- **冲突早发现**：alias 与内置保留字冲突在编译前报错中断
- **增量编译**：`dk build` 只编译版本变动或产物缺失的工具，`-f` 强制重编
- **镜像更新**：`dk update [1|2|3|4]` 支持 gh-proxy 多线路拉取，失败自动回退原始地址
- **模块隔离**：每个工具独立产物、独立构建目录，互不干扰

---

## 快速开始

### 依赖

```bash
pkg install jq git
pkg install figlet        # 可选，用于 dk logo 字符画
```

构建工具按需安装：

- Go 模块：`pkg install golang`
- C 模块：`pkg install clang`（提供 `gcc`）
- Rust 模块：`pkg install rust`
- Python 模块：`pkg install python`

> 运行 `dk status` 会扫描 `source-code/` 里实际出现的 `type`，告诉你缺哪些构建工具。

### 安装

```bash
git clone https://github.com/D-kaiser-neko/dk-dev.git ~/dk-dev
cd ~/dk-dev

# 全局调用（二选一）
ln -s ~/dk-dev/dk.sh $PREFIX/bin/dk
# 或
alias dk=~/dk-dev/dk.sh

# 首次构建并生成索引
dk build
dk list
```

`dk.sh` 会在执行脚本前按需 `chmod +x`，无需手动赋权。

---

## 命令

| 命令 | 说明 |
|---|---|
| `dk <工具> [参数...]` | 调用工具（支持 id 或别名，参数原样透传） |
| `dk list` | 列出所有已注册工具及编译状态 |
| `dk info <id>` | 查看单个工具的详细信息 |
| `dk status` | 检查依赖、索引一致性、冲突、仓库与磁盘状态 |
| `dk index` | 重建 `modules.json`（含别名与保留字冲突检查） |
| `dk which <name>` | 解析工具名到可执行文件完整路径 |
| `dk update [1\|2\|3\|4]` | 从 GitHub 拉取最新源码并赋权（可选镜像线路） |
| `dk build [-f] [id...]` | 增量编译版本变动/产物缺失的工具，`-f` 强制重编 |
| `dk clean [id]` | 清理编译产物（省略 id 则清空整个 `modules/`） |
| `dk logo` | 显示帮助信息（无参数时默认行为） |

### `dk update` 线路

```bash
dk update        # 默认线路 1: https://gh-proxy.org/
dk update 2      # 线路 2: https://v4.gh-proxy.org/（IPv4 优选，推荐）
dk update 3      # 线路 3: https://v6.gh-proxy.org/（IPv6 镜像）
dk update 4      # 线路 4: https://cdn.gh-proxy.org/（CDN 节点）
```

镜像失败会自动回退到 `https://github.com/D-kaiser-neko/dk-dev.git` 重试。更新使用 `git archive | tar` 覆盖工作树，保留 `modules/`、`modules.json`、`.git/`，完成后自动重建索引。

### `dk list` 状态

| 状态 | 含义 |
|---|---|
| `ready` | 产物存在，可直接调用 |
| `needs_build` | 已注册但 `modules/<id>/<entry>` 缺失，运行 `dk build` 修复 |

### `dk status` 退出码

| 退出码 | 含义 |
|---|---|
| `0` | 全部正常 |
| `1` | 存在 warn（如版本漂移、工作区未提交） |
| `2` | 存在 error（如缺少 `jq`、索引损坏、别名冲突） |

适合脚本串联：`dk status || dk build`。

---

## 目录结构

```
dk-dev/
├── dk.sh                       # 入口分发器（极薄，只做 exec）
├── dev                         # 可选开发者标记（.gitignore），存在时 dk update 跳过
├── docs/
│   ├── AI初始化提示.md          # 完整架构与开发规范
│   ├── module.json             # 单工具模板
│   ├── module-toolset.json     # 子目录工具集模板
│   └── module-shell-toolset.json
├── main/                       # 内置子命令（文件名 = 命令名 = 保留字）
│   ├── _common.sh              # 内部库：颜色/宽字符对齐/截断（_ 开头不参与分发）
│   ├── build.sh                # order 40
│   ├── clean.sh                # order 50
│   ├── index.sh                # order 20
│   ├── info.sh                 # order 12
│   ├── list.sh                 # order 10
│   ├── logo.sh                 # order 999
│   ├── run.sh                  # order 0
│   ├── status.sh               # order 15
│   ├── update.sh               # order 30
│   └── which.sh                # order 25
├── source-code/                # 【git】模块源码与手写 module.json
│   └── <source>/
│       ├── module.json
│       └── ...
├── modules/                    # 【.gitignore】运行时产物（扁平目录）
│   └── <id>/
│       └── <entry>
└── modules.json                # 【.gitignore】运行时索引（由 dk index 生成）
```

### 三层数据模型

| 层 | 文件 | 手写 | 进 git | 说明 |
|---|---|---|---|---|
| 1 源码声明 | `source-code/<source>/module.json` | ✅ | ✅ | 定义工具 id、版本、类型、入口、别名 |
| 2 运行时索引 | `modules.json` | ❌ | ❌ | `dk index` 生成，`dk` 运行时 O(1) 查表 |
| 3 运行时产物 | `modules/<id>/<entry>` | ❌ | ❌ | 编译/复制得到的可执行文件 |

**手写只有层 1。** `modules/` 与 `modules.json` 均被 `.gitignore` 忽略。

---

## 模块编写指南

这是项目的核心约定。所有工具通过 `source-code/<source>/module.json` 声明。

### 1. `module.json` 的基本规则

- 路径固定为 `source-code/<source>/module.json`，一个 source 目录只有一份
- **顶层直接是工具 map**：`{ "<id>": { ... }, "<id2>": { ... } }`
- **不要**包一层 `tools` 字段
- **不要**加 `schema_version`（`modules.json` 的结构才是稳定契约，`module.json` 内部格式可自由演进）
- 顶层 key 即工具 `id`：ASCII 短名（小写字母/数字/`-`/`_`/`.`），全局唯一，不能撞保留字

### 2. 字段说明

每个工具定义对象：

| 字段 | 必填 | 类型 | 说明 |
|---|---|---|---|
| `version` | ✅ | string | semver，改动时递增；`dk build` 据此判断是否重编 |
| `type` | ✅ | string | `go` / `c` / `rust` / `python` / `shell` / `binary` |
| `entry` | ✅ | string | `modules/<id>/` 下的产物名；Go/Rust 时同时是编译产物名 |
| `subpath` | ❌ | string | 工具集内子目录（相对 source 根）；省略时默认 source 根 |
| `aliases` | ❌ | string[] | 别名，全局唯一（不能撞其他 id / alias / 保留字） |
| `description` | ❌ | string | 一句话描述，`dk list` / `dk info` 展示 |
| `passthrough` | ❌ | bool | 默认 `true`，保留字段 |

### 3. 三种常见形态

#### 场景 A：单工具

一个 source 目录对应一个工具（顶层只有 1 个 key）。

`source-code/binde二进制解包/module.json`：

```json
{
  "binde": {
    "version": "0.1.0",
    "type": "go",
    "entry": "binde",
    "aliases": ["binde解包", "解包"],
    "description": "binde 二进制解包工具（按偏移切割提取）",
    "passthrough": true
  }
}
```

目录：

```
source-code/binde二进制解包/
├── module.json
├── go.mod
└── main.go
```

#### 场景 B：子目录工具集（多子项目）

一个 source 目录下多个独立构建项目，用 `subpath` 指向各自子目录。

`source-code/krkr-extract-termux/module.json`：

```json
{
  "krkr-pimg": {
    "version": "2.0.0",
    "type": "rust",
    "entry": "krkr-pimg",
    "subpath": "krkr_pimg_CG_merge",
    "aliases": ["krkr-CG"],
    "description": "krkr PSB 图像/CG 提取与合并"
  },
  "krkr-tjs": {
    "version": "0.5.0",
    "type": "rust",
    "entry": "krkr-tjs",
    "subpath": "tjs2Decompiler",
    "aliases": ["tjs2"],
    "description": "krkr2/krkrz tjs2 字节码反编译"
  },
  "krkr-voice": {
    "version": "0.1.0",
    "type": "rust",
    "entry": "krkr-voice",
    "subpath": "talk_to_voice",
    "aliases": ["talk-to-voice"],
    "description": "krkr 语音提取/合成"
  }
}
```

目录：

```
source-code/krkr-extract-termux/
├── module.json
├── krkr_pimg_CG_merge/     # subpath
│   ├── Cargo.toml
│   └── ...
├── tjs2Decompiler/         # subpath
│   ├── Cargo.toml
│   └── ...
└── talk_to_voice/          # subpath
    ├── Cargo.toml
    └── ...
```

> Rust 模块的 `entry` 必须与 `Cargo.toml` 中的 `[[bin]] name` 或 `[package] name` 一致，`dk build` 会复制 `target/release/<entry>`。

#### 场景 C：同目录多脚本（Shell / Python 工具集）

脚本都在 source 根目录，**省略 `subpath`**。

`source-code/菜单/AI类/module.json`：

```json
{
  "qwen2.5": {
    "version": "0.1.0",
    "type": "shell",
    "entry": "qwen2.5.sh",
    "description": "Qwen2.5 本地推理"
  },
  "ai": {
    "version": "0.1.0",
    "type": "shell",
    "entry": "ai.sh",
    "description": "AI 辅助工具"
  },
  "rename": {
    "version": "0.1.0",
    "type": "python",
    "entry": "rename.py",
    "description": "批量重命名"
  }
}
```

目录：

```
source-code/菜单/AI类/
├── module.json
├── qwen2.5.sh
├── ai.sh
└── rename.py
```

### 4. 各 `type` 的构建规则

`<work_dir>` = `source-code/<source>`（有 `subpath` 时为 `source-code/<source>/<subpath>`）。

| type | 构建 / 处理 | 产物位置 |
|---|---|---|
| `go` | `cd <work_dir> && go build -o <out> .` | `modules/<id>/<entry>` |
| `c` | `cd <work_dir> && gcc -o <out> *.c` | `modules/<id>/<entry>` |
| `rust` | `cargo build --release`，复制 `target/release/<entry>` | `modules/<id>/<entry>` |
| `python` | 复制 `<work_dir>/<entry>` | `modules/<id>/<entry>` |
| `shell` | 复制 `<work_dir>/<entry>` + `chmod +x` | `modules/<id>/<entry>` |
| `binary` | 复制 `<work_dir>/<entry>` + `chmod +x` | `modules/<id>/<entry>` |

构建完成后自动清理：`target/`、`build/`、`__pycache__/`、`*.o`、`*.tmp`。

### 5. 别名、保留字与冲突

内置子命令来自 `main/*.sh` 的文件名（去掉 `.sh`），当前保留字：

```
build  clean  index  info  list  logo  run  status  update  which
```

- 工具的 `id` 与 `aliases` **全局唯一**
- 不能占用保留字
- `aliases` 不能撞其他工具的 `id`
- 冲突时 `dk index` / `dk build` 预检会报错中断，并指出冲突双方

### 6. 新增工具的完整流程

```bash
# 1. 放源码与 module.json
mkdir -p source-code/mytool
# 写入源码 + source-code/mytool/module.json

# 2. 冲突预检（不编译）
dk index --check-only

# 3. 构建并重建索引
dk build mytool

# 4. 验证
dk list
dk info mytool
dk which mytool
dk mytool --help

# 5. 提交（只提交 source-code/ 与手写文件，不提交 modules/ 与 modules.json）
git add source-code/mytool
git commit -m "add mytool"
```

### 7. 常见错误

| 现象 | 原因 | 解决 |
|---|---|---|
| `unknown module: xxx` | 索引未更新或别名写错 | 跑 `dk index` / 检查 `module.json` |
| `entry missing` | 产物不存在 | `dk build <id>` |
| `list` 显示 `needs_build` | 产物缺失 | 同上 |
| `alias conflict` | 两个工具同名 | 改掉其中一个 id/alias |
| `reserved name conflict` | id/alias 撞了内置命令 | 改名 |
| `unknown type` | `type` 拼写错误 | 只用 6 种合法值 |
| 改了 `module.json` 但 `dk list` 没变 | 索引未重建 | `dk index` 或 `dk build` |
| Rust 构建找不到产物 | `entry` 与 Cargo bin 名不一致 | 对齐 `Cargo.toml` 的 `[[bin]] name` |

---

## 新增内置命令

内置命令无需注册，放 `main/<name>.sh` 并声明元数据注释即可：

```bash
#!/usr/bin/env bash
#usage: dk foo [arg]
#desc: 做某事的示例内置命令
#order: 60
#version: 0.1.0
set -euo pipefail

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
source "$DK_ROOT/main/_common.sh"

# 逻辑...
```

- `#order:` 决定在 `dk logo` 中的排序（小的在前）
- `#version:` 会被 `dk logo` / `dk status` 读取
- `<name>` 自动成为保留字
- 以下划线开头的 `main/_*.sh` 是内部库：不参与分发、不算保留字、不出现在帮助里

---

## 开发者模式

本地开发时创建空文件 `dev`：

```bash
touch ~/dk-dev/dev
```

- `dk update` 检测到 `dev` 会直接拦截退出，避免覆盖未推送的本地改动
- `dk logo` 底部会显示黄色提醒
- `.gitignore` 已忽略 `/dev`，不会被误提交

需要从远程更新时：`rm dev && dk update`，或手动 `git pull`。

---

## 常见问题

**Q: `dk <name>` 报 "no index"？**
A: 运行 `dk index` 或 `dk build` 生成 `modules.json`。

**Q: `dk list` 和 `dk status` 有什么区别？**
A: `list` 看**有哪些工具、能不能跑**；`status` 看**系统健康**（依赖、索引一致性、冲突、仓库、磁盘）。

**Q: 为什么 `modules/` 和 `modules.json` 不进 git？**
A: 它们是派生产物。`source-code/` 才是源码与声明真相源，克隆后跑一次 `dk build` 即可重建。

**Q: 改了 alias 但不改 version，`dk build` 会重编吗？**
A: 不会重编（version 未变且产物存在），但 `dk build` 结束时会重建索引，别名生效。

**Q: `dk update` 很慢？**
A: 试试 `dk update 2`（IPv4 优选）或 `dk update 4`（CDN 节点）。

---

## License

[MIT](LICENSE)