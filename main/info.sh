#!/usr/bin/env bash
#usage: dk info <id>
#desc: 查看单个工具的详细信息
#order: 12
#version: 0.1.0
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required" >&2
  exit 1
fi

if [ $# -lt 1 ]; then
  echo "用法：dk info <id>" >&2
  echo "  <id> 可以是 id 或 alias" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
source "$DK_ROOT/main/_common.sh"

INDEX="$DK_ROOT/modules.json"
if [ ! -f "$INDEX" ]; then
  echo "error: no index, run 'dk index'" >&2
  exit 1
fi

name="$1"
id=$(jq -r --arg n "$name" '.alias_index[$n] // empty' "$INDEX")
if [ -z "$id" ]; then
  echo "error: unknown module: $name" >&2
  echo "hint: dk list" >&2
  exit 1
fi

meta=$(jq -r --arg id "$id" '
  .tools[$id] as $t |
  [
    $t.path,
    $t.version,
    $t.type,
    ($t.description // ""),
    (($t.aliases // []) | join(", ")),
    ($t.source // "")
  ] | @tsv
' "$INDEX")
IFS=$'\t' read -r path version type desc aliases source_dir <<< "$meta"

full="$DK_ROOT/$path"

# ─── 产物信息 ───
if [ -f "$full" ]; then
  size=$(du -h "$full" 2>/dev/null | awk '{print $1}')
  mtime=$(date -r "$full" '+%Y-%m-%d %H:%M:%S' 2>/dev/null || echo "?")
  if [ -x "$full" ]; then
    perms="可执行"
  else
    perms="不可执行"
  fi
  status="${C_GREEN}ready${C_RESET}"
else
  size="—"
  mtime="—"
  perms="—"
  status="${C_YELLOW}needs_build${C_RESET}"
fi

# ─── 输出 ───
emit() {
  local k="$1" v="$2" kp
  pad_to kp "$k" 12
  printf '  %s%s%s %s\n' "$C_DIM" "$kp" "$C_RESET" "$v"
}

echo ""
emit "ID"       "${C_BOLD}$id${C_RESET}"
emit "描述"     "${desc:-—}"
emit "版本"     "$version"
emit "类型"     "$type"
emit "别名"     "${aliases:-—}"
emit "来源"     "${source_dir:-—}"
emit "产物"     "$path"
emit "大小"     "$size"
emit "修改时间" "$mtime"
emit "权限"     "$perms"
emit "状态"     "$status"
echo ""