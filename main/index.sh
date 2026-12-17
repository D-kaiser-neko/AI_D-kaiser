#!/usr/bin/env bash
#usage: dk index
#desc: 重建 modules.json（含别名与保留字冲突检查）
#order: 20
#version: 0.1.0
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required. install: pkg install jq" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"

CHECK_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --check-only) CHECK_ONLY=1 ;;
    *) echo "unknown arg: $arg" >&2; exit 1 ;;
  esac
done

# 1. 扫描 source-code/*/module.json
module_files=("$DK_ROOT"/source-code/*/module.json)

# 没有 source-code/module.json 时，生成空索引
if [ ! -e "${module_files[0]}" ]; then
  if [ "$CHECK_ONLY" = "1" ]; then
    exit 0
  fi
  generated_at=$(date -Iseconds)
  jq -n --arg ts "$generated_at" '{
    generated_at: $ts,
    tools: {},
    alias_index: {}
  }' > "$DK_ROOT/modules.json.tmp"
  mv "$DK_ROOT/modules.json.tmp" "$DK_ROOT/modules.json"
  echo "index generated (empty): $DK_ROOT/modules.json"
  exit 0
fi

# 2. 展开所有工具（顶层 key 即工具 id），附加 source 字段
tools_json=$(for file in "${module_files[@]}"; do
  source_name=$(basename "$(dirname "$file")")
  jq --arg source "$source_name" '
    to_entries[] | .value + {id: .key, source: $source}
  ' "$file"
done | jq -s '.')

# 3. 收集所有可解析名（id + aliases）→ owner
name_owners=$(echo "$tools_json" | jq -r '
  [.[] |
    .id as $owner |
    ([{name: $owner, owner: $owner}] +
     ((.aliases // []) | map({name: ., owner: $owner})))
  ] | flatten | .[] | "\(.name)\t\(.owner)"
')

# 4. 检查别名冲突（含 id vs id / id vs alias / alias vs alias）
dups=$(echo "$name_owners" | cut -f1 | sort | uniq -d)

if [ -n "$dups" ]; then
  {
    echo "error: alias conflict detected"
    echo ""
    while IFS= read -r name; do
      [ -z "$name" ] && continue
      echo "  name: \"$name\""
      owners=$(echo "$name_owners" | awk -F'\t' -v n="$name" '$1 == n {print $2}' | sort -u)
      while IFS= read -r owner; do
        [ -z "$owner" ] && continue
        src=$(echo "$tools_json" | jq -r --arg id "$owner" '.[] | select(.id == $id) | .source')
        echo "  claimed by: $owner (source: $src)"
      done <<< "$owners"
    done <<< "$dups"
    echo ""
    echo "fix: rename one of the conflicting names, then run 'dk index' again."
    echo "aborted: modules.json unchanged."
  } >&2
  exit 1
fi

# 5. 检查保留字冲突（main/*.sh 去掉 .sh 后缀，排除内部库 _*.sh）
reserved=$(for f in "$DK_ROOT"/main/*.sh; do
  [ -f "$f" ] || continue
  name=$(basename "$f" .sh)
  case "$name" in
    _*) continue ;;
  esac
  echo "$name"
done | sort -u)

# 6. --check-only 到此为止
if [ "$CHECK_ONLY" = "1" ]; then
  exit 0
fi

# 7. 生成 tools map（path 从 id + entry 拼出）
tools_map=$(echo "$tools_json" | jq '
  map({
    key: .id,
    value: {
      path: "modules/\(.id)/\(.entry)",
      version: .version,
      type: .type,
      description: .description,
      aliases: (.aliases // []),
      source: .source
    }
  }) | from_entries
')

# 8. 生成 alias_index（id → id，alias → id）
alias_index=$(echo "$tools_json" | jq '
  [.[] |
    .id as $owner |
    (((.aliases // []) as $aliases | ([$owner] + $aliases))
     | map({key: ., value: $owner}))
  ] | add // [] | from_entries
')

# 9. 组合并原子写入
generated_at=$(date -Iseconds)

jq -n \
  --arg ts "$generated_at" \
  --argjson tools "$tools_map" \
  --argjson alias_index "$alias_index" \
  '{
    generated_at: $ts,
    tools: $tools,
    alias_index: $alias_index
  }' > "$DK_ROOT/modules.json.tmp"

mv "$DK_ROOT/modules.json.tmp" "$DK_ROOT/modules.json"

echo "index generated: $DK_ROOT/modules.json"
echo "  tools: $(echo "$tools_map" | jq 'length')"