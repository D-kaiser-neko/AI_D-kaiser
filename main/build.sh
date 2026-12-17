#!/usr/bin/env bash
#usage: dk build [-f] [id...]
#desc: 增量编译版本变动或产物缺失的工具（-f 强制重编）
#order: 40
#version: 0.1.0
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required. install: pkg install jq" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"

FORCE=0
TARGETS=()

for arg in "$@"; do
  case "$arg" in
    -f|--force) FORCE=1 ;;
    -h|--help)
      echo "usage: dk build [-f|--force] [id...]"
      echo "  (no id)      check all tools, compile version-changed / missing"
      echo "  <id>         same, but only for given id(s)"
      echo "  -f, --force  force rebuild regardless of version"
      exit 0
      ;;
    -*) echo "unknown option: $arg" >&2; exit 1 ;;
    *) TARGETS+=("$arg") ;;
  esac
done

# ─────── helpers ───────

build_tool() {
  local type="$1" work_dir="$2" out="$3" entry="$4"
  case "$type" in
    go)
      (cd "$work_dir" && go build -o "$out" .)
      ;;
    c)
      (cd "$work_dir" && gcc -o "$out" *.c)
      ;;
    rust)
      (cd "$work_dir" && cargo build --release) || return 1
      cp "$work_dir/target/release/$entry" "$out"
      ;;
    python|shell|binary)
      cp "$work_dir/$entry" "$out" || return 1
      chmod +x "$out"
      ;;
    *)
      echo "unknown type: $type" >&2
      return 1
      ;;
  esac
}

clean_junk() {
  local dir="$1"
  rm -rf "$dir/target" "$dir/build" "$dir/__pycache__"
  find "$dir" -maxdepth 2 -name '*.o' -delete 2>/dev/null || true
  find "$dir" -maxdepth 2 -name '*.tmp' -delete 2>/dev/null || true
}

# ─────── 1. 预检（alias / 保留字冲突）───────

"$DK_ROOT/main/index.sh" --check-only

# ─────── 2. 确保 modules/ ───────

mkdir -p "$DK_ROOT/modules"

# ─────── 3. 编译循环 ───────

INDEX="$DK_ROOT/modules.json"
success=0
skipped=0
failed=0

for file in "$DK_ROOT"/source-code/*/module.json; do
  [ -f "$file" ] || continue
  source_name=$(basename "$(dirname "$file")")
  ids=$(jq -r 'keys[]' "$file")

  for id in $ids; do
    # 只编译 targets 里指定的 id
    if [ ${#TARGETS[@]} -gt 0 ]; then
      match=0
      for t in "${TARGETS[@]}"; do
        if [ "$id" = "$t" ]; then match=1; break; fi
      done
      [ "$match" = "1" ] || continue
    fi

    version=$(jq -r --arg id "$id" '.[$id].version' "$file")
    type=$(jq -r --arg id "$id" '.[$id].type' "$file")
    entry=$(jq -r --arg id "$id" '.[$id].entry' "$file")
    subpath=$(jq -r --arg id "$id" '.[$id].subpath // ""' "$file")

    entry_path="$DK_ROOT/modules/$id/$entry"

    need_compile=0
    if [ "$FORCE" = "1" ]; then
      need_compile=1
    elif [ ! -f "$INDEX" ]; then
      need_compile=1
    else
      old_version=$(jq -r --arg id "$id" '.tools[$id].version // ""' "$INDEX" 2>/dev/null || echo "")
      if [ "$old_version" != "$version" ]; then
        need_compile=1
      elif [ ! -f "$entry_path" ]; then
        need_compile=1
      fi
    fi

    if [ "$need_compile" = "0" ]; then
      skipped=$((skipped + 1))
      continue
    fi

    work_dir="$DK_ROOT/source-code/$source_name"
    if [ -n "$subpath" ]; then
      work_dir="$work_dir/$subpath"
    fi

    out_dir="$DK_ROOT/modules/$id"
    mkdir -p "$out_dir"
    out="$out_dir/$entry"

    echo "building: $id ($type)"

    if build_tool "$type" "$work_dir" "$out" "$entry" && [ -f "$out" ]; then
      success=$((success + 1))
      echo "  [ok] $id"
      clean_junk "$work_dir"
    else
      failed=$((failed + 1))
      echo "  [fail] $id" >&2
    fi
  done
done

# ─────── 4. 汇总 ───────

echo ""
echo "summary: $success built, $skipped skipped, $failed failed"

# ─────── 5. 重建索引 ───────

if [ "$success" -gt 0 ] || [ ! -f "$INDEX" ]; then
  echo ""
  "$DK_ROOT/main/index.sh" || true
fi

# ─────── 6. 退出码 ───────

if [ "$failed" -gt 0 ]; then
  exit 1
fi
exit 0