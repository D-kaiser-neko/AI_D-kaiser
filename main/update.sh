#!/usr/bin/env bash
#usage: dk update [1|2|3|4]
#desc: 从 GitHub 拉取最新源码并赋权（可选镜像线路 1/2/3/4）
#order: 30
#version: 0.1.2
set -euo pipefail

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"

# 原始仓库地址
REPO_ORIGIN="https://github.com/D-kaiser-neko/dk-dev.git"

# 四路镜像前缀（按 1/2/3/4 顺序）
MIRROR_PREFIX_1="https://gh-proxy.org/"
MIRROR_PREFIX_2="https://v4.gh-proxy.org/"
MIRROR_PREFIX_3="https://v6.gh-proxy.org/"
MIRROR_PREFIX_4="https://cdn.gh-proxy.org/"

# 颜色（仅 TTY 输出）
if [ -t 1 ]; then
  C_RESET=$'\033[0m'
  C_BOLD=$'\033[1m'
  C_DIM=$'\033[2m'
  C_YELLOW=$'\033[1;33m'
  C_CYAN=$'\033[1;36m'
  C_GREEN=$'\033[1;32m'
  C_GRAY=$'\033[90m'
  C_RED=$'\033[31m'
else
  C_RESET=""; C_BOLD=""; C_DIM=""
  C_YELLOW=""; C_CYAN=""; C_GREEN=""; C_GRAY=""; C_RED=""
fi

# ─── 开发者检测 ───
if [ -f "$DK_ROOT/dev" ]; then
  echo ""
  printf '%s  ⚠  你是开发者！%s\n' "$C_YELLOW$C_BOLD" "$C_RESET"
  echo ""
  printf '  %s检测到 dev 文件，已跳过远程更新%s\n' "$C_DIM" "$C_RESET"
  printf '  %s避免覆盖本地尚未推送的改动%s\n' "$C_DIM" "$C_RESET"
  echo ""
  printf '  %s如需更新请自行 git pull，或先移除 dev 文件后再运行 dk update%s\n' \
    "$C_GRAY" "$C_RESET"
  echo ""
  exit 1
fi

# ─── 线路选择 ───
LINE="${1:-1}"          # 默认线路 1
case "$LINE" in
  1)
    PREFIX="$MIRROR_PREFIX_1"
    LINE_DESC="gh-proxy.org（默认）"
    ;;
  2)
    PREFIX="$MIRROR_PREFIX_2"
    LINE_DESC="v4.gh-proxy.org（IPv4 优选）"
    ;;
  3)
    PREFIX="$MIRROR_PREFIX_3"
    LINE_DESC="v6.gh-proxy.org（IPv6 镜像）"
    ;;
  4)
    PREFIX="$MIRROR_PREFIX_4"
    LINE_DESC="cdn.gh-proxy.org（CDN 节点）"
    ;;
  -h|--help)
    echo "用法：dk update [1|2|3|4]"
    echo ""
    echo "线路："
    echo "  1  gh-proxy.org（默认）"
    echo "  2  v4.gh-proxy.org（IPv4 优选，推荐）"
    echo "  3  v6.gh-proxy.org（IPv6 镜像，仅 IPv6 环境用）"
    echo "  4  cdn.gh-proxy.org（CDN 节点）"
    echo ""
    echo "不传参数默认线路 1。镜像失败会自动回退到 GitHub 原始地址。"
    exit 0
    ;;
  *)
    echo "error: 未知线路 '$LINE'（可选 1/2/3/4）" >&2
    echo "hint: dk update --help" >&2
    exit 1
    ;;
esac

REPO_MIRROR="${PREFIX}${REPO_ORIGIN}"

# ─── 依赖检查 ───
if ! command -v git >/dev/null 2>&1; then
  echo "error: git 未安装" >&2
  echo "安装：pkg install git" >&2
  exit 1
fi

# ─── 克隆到临时目录（优先镜像，失败回退原始地址）───
tmp=$(mktemp -d)
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT

clone_ok=0

printf '%s拉取最新源码（线路 %s：%s）：%s%s%s\n' \
  "$C_CYAN" "$LINE" "$LINE_DESC" "$C_RESET" "$REPO_MIRROR" "$C_RESET"

if git clone --depth 1 --progress "$REPO_MIRROR" "$tmp"; then
  clone_ok=1
else
  printf '\n%s镜像拉取失败，回退到原始地址重试 ...%s\n' "$C_YELLOW" "$C_RESET"
  rm -rf "$tmp" && mkdir -p "$tmp"
  printf '%s拉取最新源码（原始）：%s%s%s\n' "$C_CYAN" "$C_RESET" "$REPO_ORIGIN" "$C_RESET"
  if git clone --depth 1 --progress "$REPO_ORIGIN" "$tmp"; then
    clone_ok=1
  fi
fi

if [ "$clone_ok" -ne 1 ]; then
  echo "error: 拉取失败（网络或仓库地址问题）" >&2
  exit 1
fi

# ─── 覆盖工作树 ───
printf '%s应用更新到 %s ...%s\n' "$C_DIM" "$DK_ROOT" "$C_RESET"

if ! git -C "$tmp" archive HEAD | tar -x -C "$DK_ROOT"; then
  echo "error: 更新应用失败" >&2
  exit 1
fi

# ─── 赋权 ───
chmod +x "$DK_ROOT/dk.sh" 2>/dev/null || true
if [ -d "$DK_ROOT/main" ]; then
  chmod +x "$DK_ROOT/main"/*.sh 2>/dev/null || true
fi

printf '%s✔ 更新完成%s\n' "$C_GREEN" "$C_RESET"
echo ""

# ─── 重建索引 ───
if command -v jq >/dev/null 2>&1 && [ -x "$DK_ROOT/main/index.sh" ]; then
  printf '%s重建索引 ...%s\n' "$C_DIM" "$C_RESET"
  if "$DK_ROOT/main/index.sh"; then
    echo ""
  else
    echo "warning: 索引重建失败，稍后手动运行 'dk index'" >&2
  fi
fi

# ─── 提示后续 ───
printf '下一步：运行 %sdk build%s 编译版本变动的工具\n' "$C_CYAN" "$C_RESET"