#!/usr/bin/env bash
#usage: dk logo
#desc: 显示本帮助信息
#order: 999
#version: 0.1.1
set -euo pipefail

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
source "$DK_ROOT/main/_common.sh"

# ─── ASCII logo ───
render_logo() {
  if command -v figlet >/dev/null 2>&1; then
    local line n=0
    while IFS= read -r line; do
      case $((n % 3)) in
        0) printf '%s%s%s\n' "$C_CYAN" "$line" "$C_RESET" ;;
        1) printf '%s%s%s\n' "$C_SKY"  "$line" "$C_RESET" ;;
        2) printf '%s%s%s\n' "$C_BLUE" "$line" "$C_RESET" ;;
      esac
      n=$((n + 1))
    done < <(figlet -f slant -w 120 "D-kaiser-dev")
  else
    printf '%s  D-kaiser-dev%s\n' "$C_CYAN" "$C_RESET"
    printf '%s  （安装 figlet 可显示完整字符画：pkg install figlet）%s\n' \
      "$C_DIM" "$C_RESET"
  fi
}

render_logo

# ─── 版本 ───
VERSION=$(awk 'FNR<=15 && /^#version:/ { v=substr($0,10); sub(/^[ \t]+/,"",v); sub(/\r$/,"",v); print v; exit }' "$DK_ROOT/main/logo.sh")
[ -z "$VERSION" ] && VERSION="unknown"

echo ""
printf '  %sTermux 模块化工具调度器  v%s%s\n' "$C_DIM" "$VERSION" "$C_RESET"
echo ""
printf '  %s仓库地址：%s%shttps://github.com/D-kaiser-neko/dk-dev%s\n' \
  "$C_GRAY" "$C_RESET" "$C_LINK" "$C_RESET"
echo ""

# ─── 动态用法 ───
printf '  %s用法：%s\n' "$C_BOLD$C_CYAN" "$C_RESET"

# 一次 awk 扫所有 main/*.sh,输出: order<TAB>usage<TAB>desc(已按 order 排序)
mapfile -t LINES < <(
  awk '
    BEGIN { cur=""; cur_usage=""; cur_desc=""; cur_order=999; skip=0; cur_name="" }

    FNR == 1 {
      if (cur != "" && !skip && cur_desc != "") {
        u = (cur_usage == "" ? "dk " cur_name : cur_usage)
        print cur_order "\t" u "\t" cur_desc
      }
      cur = FILENAME
      cur_name = FILENAME
      sub(/^.*\//, "", cur_name)
      sub(/\.sh$/, "", cur_name)
      skip = (cur_name ~ /^_/)
      cur_usage = ""; cur_desc = ""; cur_order = 999
    }

    FNR > 15 { next }
    /^#usage:/ { cur_usage = substr($0, 8); sub(/^[ \t]+/, "", cur_usage); sub(/\r$/, "", cur_usage) }
    /^#desc:/  { cur_desc  = substr($0, 7); sub(/^[ \t]+/, "", cur_desc);  sub(/\r$/, "", cur_desc) }
    /^#order:/ { cur_order = substr($0, 8) + 0 }

    END {
      if (cur != "" && !skip && cur_desc != "") {
        u = (cur_usage == "" ? "dk " cur_name : cur_usage)
        print cur_order "\t" u "\t" cur_desc
      }
    }
  ' "$DK_ROOT"/main/*.sh | sort -n -k1,1
)

# 计算最大 usage 宽度（usage 全是 ASCII，${#} 即显示宽度）
max_w=20
for line in "${LINES[@]}"; do
  rest="${line#*$'\t'}"
  usage="${rest%%$'\t'*}"
  w=${#usage}
  [ "$w" -gt "$max_w" ] && max_w=$w
done
max_w=$((max_w + 2))

# 输出（printf 的 %-*s 直接按宽度左对齐，零 fork）
for line in "${LINES[@]}"; do
  rest="${line#*$'\t'}"
  usage="${rest%%$'\t'*}"
  desc="${rest#*$'\t'}"
  printf '  %s%-*s%s %s%s%s\n' \
    "$C_BOLD" "$max_w" "$usage" "$C_RESET" \
    "$C_DIM" "$desc" "$C_RESET"
done

echo ""
printf '  %s文档：%s%s%s/docs/AI初始化提示.md%s\n' \
  "$C_GRAY" "$C_RESET" "$C_LINK" "$DK_ROOT" "$C_RESET"

if [ -f "$DK_ROOT/dev" ]; then
  echo ""
  printf '  %s⚠ 当前为开发者模式（检测到 dev 文件），dk update 将跳过远程更新%s\n' \
    "$C_YELLOW" "$C_RESET"
fi