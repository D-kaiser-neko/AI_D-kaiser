#!/usr/bin/env bash
#usage: dk status
#desc: 检查 dk 系统健康状况与待修复项
#order: 15
#version: 0.1.0
set -euo pipefail

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
source "$DK_ROOT/main/_common.sh"

# ─── 计数器 ───
n_ok=0
n_warn=0
n_err=0

ok()   { n_ok=$((n_ok+1));   printf '  %s✓%s %s\n' "$C_GREEN"  "$C_RESET" "$1"; }
warn() { n_warn=$((n_warn+1)); printf '  %s⚠%s %s\n' "$C_YELLOW" "$C_RESET" "$1"; }
err()  { n_err=$((n_err+1));  printf '  %s✗%s %s\n' "$C_RED"    "$C_RESET" "$1"; }

section() {
  echo ""
  printf '%s[%s]%s\n' "$C_BOLD$C_CYAN" "$1" "$C_RESET"
}

# ════════════════════════════════════════════════════════════════
#  头部
# ════════════════════════════════════════════════════════════════

dk_ver=$(awk 'FNR<=15 && /^#version:/ { v=substr($0,10); sub(/^[ \t]+/,"",v); print v; exit }' "$DK_ROOT/main/logo.sh" 2>/dev/null)
[ -z "$dk_ver" ] && dk_ver="unknown"

printf '\n  %sdk status%s  —  v%s\n' "$C_BOLD$C_CYAN" "$C_RESET" "$dk_ver"

# ════════════════════════════════════════════════════════════════
#  [环境依赖]
# ════════════════════════════════════════════════════════════════

section "环境依赖"

if command -v jq >/dev/null 2>&1; then
  ok "jq — $(command -v jq)"
else
  err "jq 未安装（必需，pkg install jq）"
fi

if command -v git >/dev/null 2>&1; then
  ok "git — $(command -v git)"
else
  warn "git 未安装（dk update 不可用，pkg install git）"
fi

# 动态检查构建工具：只看 source-code/ 里实际用到的 type
shopt -s nullglob
mfs=("$DK_ROOT"/source-code/*/module.json)
shopt -u nullglob

all_types=""
if [ ${#mfs[@]} -gt 0 ] && command -v jq >/dev/null 2>&1; then
  all_types=$(jq -s '[.[] | to_entries[] | .value.type] | unique | .[]' "${mfs[@]}" 2>/dev/null || true)
fi

if [ -n "$all_types" ]; then
  for t in $all_types; do
    case "$t" in
      go)
        if command -v go >/dev/null 2>&1; then
          v=$(go version 2>/dev/null | awk '{print $3}')
          ok "go — $v"
        else
          err "go 未安装（有 go 类型模块）"
        fi
        ;;
      c)
        if command -v gcc >/dev/null 2>&1; then
          v=$(gcc --version 2>/dev/null | head -1 | awk '{print $NF}')
          ok "gcc — $v"
        else
          err "gcc 未安装（有 c 类型模块）"
        fi
        ;;
      rust)
        if command -v cargo >/dev/null 2>&1; then
          v=$(cargo --version 2>/dev/null | awk '{print $2}')
          ok "cargo — $v"
        else
          err "cargo 未安装（有 rust 类型模块）"
        fi
        ;;
      python)
        if command -v python3 >/dev/null 2>&1; then
          v=$(python3 --version 2>/dev/null | awk '{print $2}')
          ok "python3 — $v"
        else
          err "python3 未安装（有 python 类型模块）"
        fi
        ;;
    esac
  done
else
  ok "无需额外构建工具"
fi

if command -v figlet >/dev/null 2>&1; then
  ok "figlet — $(command -v figlet)"
else
  warn "figlet 未安装（可选，仅影响 logo 显示）"
fi

# ════════════════════════════════════════════════════════════════
#  [索引一致性]
# ════════════════════════════════════════════════════════════════

section "索引一致性"

INDEX="$DK_ROOT/modules.json"

if [ ! -f "$INDEX" ]; then
  err "modules.json 不存在（运行 dk index 生成）"
else
  if command -v jq >/dev/null 2>&1; then
    gen_at=$(jq -r '.generated_at // "未知"' "$INDEX")
    tool_count=$(jq '.tools | length' "$INDEX")
    ok "modules.json 已生成（$gen_at，$tool_count 个工具）"

    # 索引 vs 源码清单 mtime
    newer_count=0
    newer_files=""
    if [ ${#mfs[@]} -gt 0 ]; then
      for mf in "${mfs[@]}"; do
        if [ "$mf" -nt "$INDEX" ]; then
          newer_count=$((newer_count + 1))
          src_name=$(basename "$(dirname "$mf")")
          if [ -z "$newer_files" ]; then
            newer_files="$src_name"
          else
            newer_files="$newer_files, $src_name"
          fi
        fi
      done
    fi
    if [ "$newer_count" -gt 0 ]; then
      warn "$newer_count 个源码清单比索引更新（$newer_files）→ dk index"
    else
      ok "索引为最新"
    fi

    # 缓存索引里的 id → version
    declare -A idx_ver=()
    while IFS=$'\t' read -r _id _ver; do
      [ -z "$_id" ] && continue
      idx_ver["$_id"]="$_ver"
    done < <(jq -r '.tools | to_entries[] | "\(.key)\t\(.value.version)"' "$INDEX")

    # 版本漂移检查
    drift_count=0
    drift_ids=""
    if [ ${#mfs[@]} -gt 0 ]; then
      for mf in "${mfs[@]}"; do
        while IFS=$'\t' read -r _id _src_ver; do
          [ -z "$_id" ] && continue
          _idx_ver="${idx_ver[$_id]:-}"
          if [ -z "$_idx_ver" ] || [ "$_idx_ver" != "$_src_ver" ]; then
            drift_count=$((drift_count + 1))
            if [ -z "$drift_ids" ]; then
              drift_ids="$_id"
            else
              drift_ids="$drift_ids, $_id"
            fi
          fi
        done < <(jq -r 'to_entries[] | "\(.key)\t\(.value.version)"' "$mf" 2>/dev/null)
      done
    fi
    if [ "$drift_count" -gt 0 ]; then
      warn "$drift_count 个工具版本有更新未编译（$drift_ids）→ dk build"
    else
      ok "所有版本已同步"
    fi

    # 产物缺失检查
    miss_count=0
    miss_ids=""
    while IFS=$'\t' read -r _id _path; do
      [ -z "$_id" ] && continue
      if [ ! -f "$DK_ROOT/$_path" ]; then
        miss_count=$((miss_count + 1))
        if [ -z "$miss_ids" ]; then
          miss_ids="$_id"
        else
          miss_ids="$miss_ids, $_id"
        fi
      fi
    done < <(jq -r '.tools | to_entries[] | "\(.key)\t\(.value.path)"' "$INDEX")
    if [ "$miss_count" -gt 0 ]; then
      warn "$miss_count 个产物缺失（$miss_ids）→ dk build"
    else
      ok "所有产物就位"
    fi

    # 多余目录检查
    if [ -d "$DK_ROOT/modules" ]; then
      orphan_count=0
      orphan_ids=""
      shopt -s nullglob
      for d in "$DK_ROOT/modules"/*/; do
        _id=$(basename "$d")
        if ! jq -e --arg id "$_id" '.tools[$id]' "$INDEX" >/dev/null 2>&1; then
          orphan_count=$((orphan_count + 1))
          if [ -z "$orphan_ids" ]; then
            orphan_ids="$_id"
          else
            orphan_ids="$orphan_ids, $_id"
          fi
        fi
      done
      shopt -u nullglob
      if [ "$orphan_count" -gt 0 ]; then
        warn "$orphan_count 个未注册目录在 modules/ 中（$orphan_ids）→ dk clean <id>"
      fi
    fi
  fi
fi

# ════════════════════════════════════════════════════════════════
#  [冲突检查]
# ════════════════════════════════════════════════════════════════

section "冲突检查"

if [ -x "$DK_ROOT/main/index.sh" ]; then
  if out=$("$DK_ROOT/main/index.sh" --check-only 2>&1); then
    ok "无 alias / 保留字冲突"
  else
    err "存在冲突（运行 dk index 查看详情）"
    printf '%s\n' "$out" | sed 's/^/    /'
  fi
else
  warn "index.sh 不可执行，跳过冲突检查"
fi

# ════════════════════════════════════════════════════════════════
#  [仓库状态]
# ════════════════════════════════════════════════════════════════

section "仓库状态"

if [ -d "$DK_ROOT/.git" ] && command -v git >/dev/null 2>&1; then
  branch=$(git -C "$DK_ROOT" rev-parse --abbrev-ref HEAD 2>/dev/null || echo "?")
  ok "git 仓库（分支 $branch）"

  # 工作区
  dirty_count=$(git -C "$DK_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')
  if [ "$dirty_count" -eq 0 ]; then
    ok "工作区干净"
  else
    warn "工作区有 $dirty_count 处未提交修改"
  fi

  # ahead / behind
  if git -C "$DK_ROOT" rev-parse --abbrev-ref '@{u}' >/dev/null 2>&1; then
    ahead=$(git -C "$DK_ROOT" rev-list --count '@{u}..HEAD' 2>/dev/null || echo 0)
    behind=$(git -C "$DK_ROOT" rev-list --count 'HEAD..@{u}' 2>/dev/null || echo 0)
    if [ "$ahead" -eq 0 ] && [ "$behind" -eq 0 ]; then
      ok "与上游同步"
    elif [ "$behind" -gt 0 ]; then
      warn "落后上游 $behind 个提交（dk update）"
    else
      ok "领先上游 $ahead 个提交（未推送）"
    fi
  else
    warn "未设置上游分支"
  fi
else
  warn "非 git 仓库（dk update 不可用）"
fi

if [ -f "$DK_ROOT/dev" ]; then
  warn "开发者模式已开启（dev 文件存在，dk update 将被跳过）"
fi

# ════════════════════════════════════════════════════════════════
#  [磁盘占用]
# ════════════════════════════════════════════════════════════════

section "磁盘占用"

if command -v du >/dev/null 2>&1; then
  if [ -d "$DK_ROOT/modules" ]; then
    _size=$(du -sh "$DK_ROOT/modules" 2>/dev/null | awk '{print $1}')
    ok "modules/ — $_size"
  else
    ok "modules/ — 尚未生成"
  fi
  if [ -d "$DK_ROOT/source-code" ]; then
    _size=$(du -sh "$DK_ROOT/source-code" 2>/dev/null | awk '{print $1}')
    ok "source-code/ — $_size"
  fi

  # 构建垃圾残留
  junk_count=0
  while IFS= read -r _j; do
    [ -z "$_j" ] && continue
    junk_count=$((junk_count + 1))
  done < <(find "$DK_ROOT/source-code" -maxdepth 4 -type d \( -name 'target' -o -name 'build' -o -name '__pycache__' \) 2>/dev/null)

  if [ "$junk_count" -gt 0 ]; then
    warn "$junk_count 处构建垃圾残留（dk build 会自动清理）"
  else
    ok "无构建垃圾残留"
  fi
fi

# ════════════════════════════════════════════════════════════════
#  汇总
# ════════════════════════════════════════════════════════════════

echo ""
sep=""
for ((i=0; i<48; i++)); do sep+="═"; done
printf '  %s%s%s\n' "$C_DIM" "$sep" "$C_RESET"
printf '  汇总：%s%d ok%s，%s%d warn%s，%s%d error%s\n' \
  "$C_GREEN"  "$n_ok"   "$C_RESET" \
  "$C_YELLOW" "$n_warn" "$C_RESET" \
  "$C_RED"    "$n_err"  "$C_RESET"

if [ "$n_err" -gt 0 ]; then
  printf '  建议：先修复 error 项\n'
  exit 2
elif [ "$n_warn" -gt 0 ]; then
  printf '  建议：检查 warn 项\n'
  exit 1
fi
printf '  %s全部正常%s\n' "$C_GREEN" "$C_RESET"
exit 0