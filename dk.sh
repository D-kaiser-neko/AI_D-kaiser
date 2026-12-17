#!/usr/bin/env bash
set -euo pipefail

DK_ROOT="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
export DK_ROOT

if [ $# -eq 0 ]; then
  target="$DK_ROOT/main/logo.sh"
  [ -x "$target" ] || chmod +x "$target" 2>/dev/null || true
  exec "$target"
fi

cmd="$1"
shift

# 内建子命令优先（以下划线开头的内部库不参与分发）
if [ -f "$DK_ROOT/main/$cmd.sh" ]; then
  case "$cmd" in
    _*)
      # 内部库，跳过，走用户模块 fallback
      ;;
    *)
      target="$DK_ROOT/main/$cmd.sh"
      [ -x "$target" ] || chmod +x "$target" 2>/dev/null || true
      exec "$target" "$@"
      ;;
  esac
fi

# 用户模块 fallback
target="$DK_ROOT/main/run.sh"
[ -x "$target" ] || chmod +x "$target" 2>/dev/null || true
exec "$target" "$cmd" "$@"