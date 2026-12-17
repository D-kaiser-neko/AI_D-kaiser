#!/usr/bin/env bash
#usage: dk <工具> [参数...]
#desc: 调用工具（支持 id 或别名，参数原样透传）
#order: 0
#version: 0.1.0
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required. install: pkg install jq" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"

if [ $# -lt 1 ]; then
  echo "usage: dk <name> [args...]" >&2
  exit 1
fi

name="$1"
shift

INDEX="$DK_ROOT/modules.json"

if [ ! -f "$INDEX" ]; then
  echo "error: no index, run 'dk index' first" >&2
  exit 1
fi

# 查 alias_index 得到 canonical id
id=$(jq -r --arg name "$name" '.alias_index[$name] // empty' "$INDEX")
if [ -z "$id" ]; then
  echo "error: unknown module: $name" >&2
  echo "hint: run 'dk list' to see available modules" >&2
  exit 1
fi

# 取 path
path=$(jq -r --arg id "$id" '.tools[$id].path // empty' "$INDEX")
if [ -z "$path" ]; then
  echo "error: module '$id' has no path in index" >&2
  echo "hint: run 'dk index' to regenerate" >&2
  exit 1
fi

full="$DK_ROOT/$path"
if [ ! -f "$full" ]; then
  echo "error: entry missing: $path" >&2
  echo "hint: run 'dk update $id'" >&2
  exit 1
fi

if [ ! -x "$full" ]; then
  chmod +x "$full" || true
fi

# exec：信号与退出码透传
exec "$full" "$@"