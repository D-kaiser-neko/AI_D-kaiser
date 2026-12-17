#!/usr/bin/env bash
#usage: dk clean [id]
#desc: 清理编译产物（省略 id 则清空整个 modules/）
#order: 50
#version: 0.1.0
set -euo pipefail

DK_ROOT="${DK_ROOT:-$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)}"

if [ $# -eq 0 ]; then
  if [ -d "$DK_ROOT/modules" ]; then
    rm -rf "$DK_ROOT/modules"
    echo "cleaned: modules/"
  else
    echo "nothing to clean (modules/ not found)"
  fi
  exit 0
fi

id="$1"
dir="$DK_ROOT/modules/$id"

if [ -d "$dir" ]; then
  rm -rf "$dir"
  echo "cleaned: modules/$id"
else
  echo "not found: modules/$id" >&2
  exit 1
fi