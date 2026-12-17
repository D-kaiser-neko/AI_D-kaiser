#!/usr/bin/env bash
#usage: dk which <name>
#desc: 解析工具名到可执行文件路径
#order: 25
#version: 0.1.0
set -euo pipefail

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required" >&2
  exit 1
fi

if [ $# -lt 1 ]; then
  echo "用法：dk which <name>" >&2
  echo "  <name> 可以是 id 或 alias" >&2
  exit 1
fi

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"
INDEX="$DK_ROOT/modules.json"

if [ ! -f "$INDEX" ]; then
  echo "error: no index, run 'dk index'" >&2
  exit 1
fi

name="$1"
id=$(jq -r --arg n "$name" '.alias_index[$n] // empty' "$INDEX")
if [ -z "$id" ]; then
  echo "error: unknown module: $name" >&2
  exit 1
fi

path=$(jq -r --arg id "$id" '.tools[$id].path // empty' "$INDEX")
if [ -z "$path" ]; then
  echo "error: module '$id' has no path in index" >&2
  exit 1
fi

full="$DK_ROOT/$path"
if [ ! -f "$full" ]; then
  echo "error: entry missing: $path" >&2
  echo "hint: dk build $id" >&2
  exit 1
fi

printf '%s\n' "$full"