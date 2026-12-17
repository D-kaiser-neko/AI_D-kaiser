#!/usr/bin/env bash
# 内部公共函数库（下划线开头，不参与分发/logo/保留字）
# 被 list.sh / logo.sh / status.sh 等 source

_DW=0

# ─── 颜色 ───
if [ -t 1 ]; then
  C_RESET=$'\033[0m'
  C_BOLD=$'\033[1m'
  C_DIM=$'\033[2m'
  C_CYAN=$'\033[1;36m'
  C_SKY=$'\033[1;38;5;45m'
  C_BLUE=$'\033[1;34m'
  C_LINK=$'\033[1;38;5;39m'
  C_GRAY=$'\033[90m'
  C_YELLOW=$'\033[1;33m'
  C_GREEN=$'\033[1;32m'
  C_MAGENTA=$'\033[35m'
  C_RED=$'\033[31m'
else
  C_RESET=""; C_BOLD=""; C_DIM=""; C_CYAN=""
  C_SKY=""; C_BLUE=""; C_LINK=""; C_GRAY=""
  C_YELLOW=""; C_GREEN=""; C_MAGENTA=""; C_RED=""
fi

# ─── 显示宽度（零 fork）───
# 内部计算,结果写入全局 _DW
_dwidth_calc() {
  local s="$1"
  # ASCII 快速路径
  if [[ "$s" != *[!-~]* ]]; then
    _DW=${#s}
    return
  fi
  local w=0 i n c cp
  n=${#s}
  for ((i=0; i<n; i++)); do
    c="${s:i:1}"
    printf -v cp '%d' "'$c" 2>/dev/null || cp=32
    if [ "$cp" -lt 128 ]; then
      w=$((w+1))
    elif { [ "$cp" -ge 11904 ] && [ "$cp" -le 55203 ]; } || \
         { [ "$cp" -ge 12352 ] && [ "$cp" -le 12447 ]; } || \
         { [ "$cp" -ge 63744 ] && [ "$cp" -le 64255 ]; } || \
         { [ "$cp" -ge 65280 ] && [ "$cp" -le 65519 ]; } || \
         { [ "$cp" -ge 131072 ] && [ "$cp" -le 196607 ]; }; then
      w=$((w+2))
    else
      w=$((w+1))
    fi
  done
  _DW=$w
}

# 打印宽度（保留兼容,会 fork）
dwidth() {
  _dwidth_calc "$1"
  echo "$_DW"
}

# 将 $2 右补空格到宽度 $3,结果写入变量 $1（零 fork）
pad_to() {
  local _var="$1" s="$2" target="$3"
  _dwidth_calc "$s"
  local pad_n=$((target - _DW))
  [ $pad_n -lt 0 ] && pad_n=0
  printf -v "$_var" '%s%*s' "$s" $pad_n ''
}

# 兼容旧调用:输出到 stdout（会 fork,新代码别用）
pad() {
  local s="$1" target="$2"
  _dwidth_calc "$s"
  local pad_n=$((target - _DW))
  [ $pad_n -lt 0 ] && pad_n=0
  printf '%s%*s' "$s" $pad_n ''
}

# 将 $2 截断到最大宽度 $3 并加 …,结果写入变量 $1（零 fork）
trunc_to() {
  local _var="$1" s="$2" max="$3"
  _dwidth_calc "$s"
  if [ "$_DW" -le "$max" ]; then
    printf -v "$_var" '%s' "$s"
    return
  fi
  local out="" w=0 i n c cp cw
  n=${#s}
  for ((i=0; i<n; i++)); do
    c="${s:i:1}"
    printf -v cp '%d' "'$c" 2>/dev/null || cp=32
    if [ "$cp" -lt 128 ]; then
      cw=1
    elif { [ "$cp" -ge 11904 ] && [ "$cp" -le 55203 ]; } || \
         { [ "$cp" -ge 12352 ] && [ "$cp" -le 12447 ]; } || \
         { [ "$cp" -ge 63744 ] && [ "$cp" -le 64255 ]; } || \
         { [ "$cp" -ge 65280 ] && [ "$cp" -le 65519 ]; } || \
         { [ "$cp" -ge 131072 ] && [ "$cp" -le 196607 ]; }; then
      cw=2
    else
      cw=1
    fi
    if [ $((w + cw)) -gt $((max - 1)) ]; then
      break
    fi
    out+="$c"
    w=$((w + cw))
  done
  printf -v "$_var" '%s…' "$out"
}