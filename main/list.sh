#!/usr/bin/env bash
#usage: dk list
#desc: 列出所有已注册工具及编译状态
#order: 10
#version: 0.1.1
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required. install: pkg install jq" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
source "$DK_ROOT/main/_common.sh"

INDEX="$DK_ROOT/modules.json"

if [ ! -f "$INDEX" ]; then
  echo "no index found, run 'dk index' to generate" >&2
  exit 1
fi

# 用一次 jq 输出所有行 + 空的判断
mapfile -t rows < <(jq -r '
  .tools | to_entries | sort_by(.value.source, .key) | .[] |
  "\(.value.source)\t\(.key)\t\(.value.version)\t\(.value.type)\t\(.value.path)\t\(.value.description // "")"
' "$INDEX")

if [ ${#rows[@]} -eq 0 ]; then
  echo "no modules registered"
  exit 0
fi

TERM_COLS="${COLUMNS:-$(tput cols 2>/dev/null || echo 80)}"

COL_SRC=20
COL_ID=12
COL_VER=7
COL_TYPE=6
COL_STATUS=11
FIXED=$((COL_SRC + COL_ID + COL_VER + COL_TYPE + COL_STATUS + 6))
DESC_MAX=$((TERM_COLS - FIXED))
[ "$DESC_MAX" -lt 10 ] && DESC_MAX=10

# ─── 表头 ───
pad_to h_src 'SOURCE'    $COL_SRC
pad_to h_id  'ID'        $COL_ID
pad_to h_ver 'VER'       $COL_VER
pad_to h_type 'TYPE'     $COL_TYPE
pad_to h_status 'STATUS' $COL_STATUS

printf '%s%s %s %s %s %s %s%s\n' \
  "$C_BOLD$C_CYAN" \
  "$h_src" "$h_id" "$h_ver" "$h_type" "$h_status" \
  "DESCRIPTION" \
  "$C_RESET"

# ─── 分隔线 ───
sep=""
for ((i=0; i<TERM_COLS; i++)); do sep+="─"; done
printf '%s%s%s\n' "$C_DIM" "$sep" "$C_RESET"

# ─── 数据行（零 fork 循环）───
for row in "${rows[@]}"; do
  IFS=$'\t' read -r source id version type path desc <<< "$row"

  if [ -f "$DK_ROOT/$path" ]; then
    status="ready"; status_color="$C_GREEN"
  else
    status="needs_build"; status_color="$C_YELLOW"
  fi

  trunc_to source_s "$source" $COL_SRC
  trunc_to id_s     "$id"     $COL_ID
  trunc_to desc_s   "$desc"   $DESC_MAX

  pad_to source_p "$source_s" $COL_SRC
  pad_to id_p     "$id_s"     $COL_ID
  pad_to ver_p    "$version"  $COL_VER
  pad_to type_p   "$type"     $COL_TYPE
  pad_to status_p "$status"   $COL_STATUS

  printf '%s%s%s %s%s%s %s%s%s %s%s%s %s%s%s %s%s%s\n' \
    "$C_BLUE"       "$source_p" "$C_RESET" \
    "$C_BOLD"       "$id_p"     "$C_RESET" \
    "$C_CYAN"       "$ver_p"    "$C_RESET" \
    "$C_MAGENTA"    "$type_p"   "$C_RESET" \
    "$status_color" "$status_p" "$C_RESET" \
    "$C_DIM"        "$desc_s"   "$C_RESET"
done