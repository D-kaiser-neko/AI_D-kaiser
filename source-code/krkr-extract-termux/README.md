# krkr-extract-termux

**在 Termux（Android）环境下运行的 KrKr（Kirikiri / Kirikiri-Z）引擎资源提取、分析与转换工具集合，主要使用 Rust 编写。**

本仓库汇集多个可在 Termux 中独立构建的工具，分别面向 **CG 提取与遮罩合并**、**语音资源处理**，以及 **TJS2 字节码反编译**等。其中 `amadeus-emote-loader` 为原样引入的上游依赖 crate。

## 📦 内容构成

| 部分 | 性质 | 用途 | 许可证 |
| :--- | :--- | :--- | :--- |
| **`krkr_pimg_CG_merge`**（pimg-merge） | 本工具（自有代码） | 将 PIMG/PSB 分层 CG 批量合成为 PNG（底图 + 差分/遮罩） | MIT（根目录） |
| **`talk_to_voice`** | 本工具（自有代码） | KrKr PSB 语音/音频资源处理，产物 `krkr-voice` | MIT（根目录） |
| **`tjs2Decompiler`** | **上游项目**（原样引入） | TJS2 字节码反汇编 / SSA / HLIR / 反编译 | **MPL-2.0** |
| **`amadeus-emote-loader`** | **上游项目**（原样引入，未修改） | E-mote（EMT/PSB）模型数据解析与烘焙 | **Apache-2.0** |

`amadeus-emote-loader` 位于 `krkr_pimg_CG_merge/crates/amadeus-emote-loader/`，是 `krkr_pimg_CG_merge` 的依赖 crate，版权与许可证独立于本仓库自有代码。

## 🧩 本工具介绍

### krkr_pimg_CG_merge（pimg-merge 1.0.0）— 手机 KrKr 引擎 CG 提取合并遮罩图工具

将 **PIMG/PSB 分层 CG 批量合成为 PNG（底图 + 差分）**，面向 Android 手机环境，无需桌面级 GUI。核心解析依赖 [`amadeus-emote-loader`](https://github.com/Mieluoxxx/amadeus-emote-loader)。

**环境**

- Android
- MT 管理器 与 Termux

**安装**

下载发布包，解压，内含教程。遇到问题可提 Issue 或在本仓库讨论。

**用途**

提取 KrKr 未加密的 `.pimg` CG（PSB 容器）并合成遮罩图。

**教程流程**

1. 用 KrKr 模拟器的「转换 / 解密封包」功能解密 `.xp3`。CG 通常位于 `evimage.xp3`、`patch.xp3`，或 `data.xp3` 内的 `evimage` 目录。
2. 将其中解出的 `.pimg`（如 `ev106a.pimg`）解压到工作目录。
3. 按正确方式传参运行脚本。需要基础的 MT 管理器或 Termux 使用能力。

**注意：内存膨胀**

合并过程内存膨胀极大，**约一张 `.pimg` 可膨胀 10000 倍**（例如 `0.3124MB → 32.46MB`）。请注意设备内存，必要时分批处理。

构建后位于 `krkr_pimg_CG_merge/target/release/` 的核心可执行文件：

| 二进制 | 用途 |
| :--- | :--- |
| `pimg` | `.pimg` / PSB 图像提取与合成 |
| `emote-loader` | E-mote PSB 烘焙（基于 `amadeus-emote-loader`） |
| `psb-normalize`、`psb-parts`、`psb-resources`、`psb-roundtrip` | PSB 规范化、部件求值、资源导出、往返校验 |

### talk_to_voice — KrKr 语音资源处理

从 KrKr 的 PSB 数据中处理与语音/音频相关的资源，构建产物为 `krkr-voice`。具体支持范围以 `talk_to_voice/src/` 源码为准。

## 🔗 上游项目与相关链接

### tjs2Decompiler — MPL-2.0

- **官网 / 源码**：https://github.com/xmoezzz/tjs2Decompiler
- **许可证**：**Mozilla Public License 2.0（MPL-2.0）**
- **版权**：归上游作者 **xmoezzz** 所有。
- **功能概要**：TJS2（Kirikiri2 / Kirikiri-Z）字节码加载与反汇编，支持 `disasm`、`tjs`（反编译）、`ssa` / `--hlir`、`emit-tjs` 子命令，产物为 `tjs2dec`。
- **本仓库中的状态**：以源码形式引入，MPL-2.0 许可证全文见 `tjs2Decompiler/` 目录下的 `LICENSE`（如尚未包含，应从上游补全）。根目录 MIT 许可证不覆盖此部分。

### amadeus-emote-loader — Apache-2.0

- **官网 / 源码**：https://github.com/Mieluoxxx/amadeus-emote-loader
- **许可证**：**Apache License 2.0**。上游 README 明确“本仓库自有代码用 **Apache-2.0**，正文见 `LICENSE`”。
- **版权**：归上游作者 **Mieluoxxx** 所有。
- **功能概要**：E-mote（EMT/PSB）模型数据层。不含渲染，只负责把解包后的模型数据整理成运行时可直接 `loadData()` 的 PSB，附带 metadata 与部件查表 JSON。
- **本仓库中的状态**：位于 `krkr_pimg_CG_merge/crates/amadeus-emote-loader/`，**与上游源码逐文件一致，未做任何修改**。仅未保留上游的 `.gitignore` 与 `Cargo.lock`（依赖锁定由上层工程统一管理）。由于未修改任何源文件，不触发 Apache-2.0 Section 4(b) 的“标明修改”义务。Apache-2.0 许可证全文见该目录下 `LICENSE`。

### 其他相关链接

- 作者主页 / 项目：https://github.com/D-kaiser-neko/D-kaiser-dev
- Termux：https://termux.dev/en/
- MT 管理器：https://mt.cc/

## 🛠️ 构建

各子项目独立构建。确保已安装 Rust 工具链：

```bash
pkg update
pkg install rust binutils   # Termux
```

```bash
cd krkr_pimg_CG_merge && cargo build --release
cd talk_to_voice && cargo build --release
cd tjs2Decompiler && cargo build --release
```

产物位于各目录下的 `target/release/`。根目录 `.gitignore` 已忽略所有 `target/`。

## 📄 许可证（分模块许可）

| 范围 | 许可证 |
| :--- | :--- |
| 仓库根目录及 `krkr_pimg_CG_merge`（除 `amadeus-emote-loader` 外）、`talk_to_voice` 的自有代码 | **MIT**（见根目录 `LICENSE`） |
| `tjs2Decompiler/` | **MPL-2.0** |
| `krkr_pimg_CG_merge/crates/amadeus-emote-loader/` | **Apache-2.0** |

**根目录 MIT `LICENSE` 不覆盖、不替代** `tjs2Decompiler` 的 MPL-2.0，也不覆盖 `amadeus-emote-loader` 的 Apache-2.0。`tjs2Decompiler` 与 `amadeus-emote-loader` 的版权分别归其上游作者所有；本仓库仅以源码形式再分发，遵守各自许可证条款。`amadeus-emote-loader` 为未修改的原样引入，无需 Apache-2.0 Section 4(b) 修改声明。

## ⚠️ 使用提醒

本仓库工具面向 KrKr 引擎资源的**研究、提取与分析**。请确保你对所处理的游戏资源拥有合法使用权，并遵守相关法律法规与游戏 EULA。不同 KrKr 版本、加密方式与 PSB 格式变体存在差异；兼容性以实际测试为准。