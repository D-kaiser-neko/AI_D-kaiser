#!/usr/bin/env bash
# ============================================================
#  nimail.sh — NiMail.cn 十分钟临时邮箱 CLI
#  依赖: bash + curl + jq   (Termux: pkg install curl jq)
#  仅供学习和临时系统测试，请勿用于非法用途
# ============================================================
set -u

API="https://www.nimail.cn/api"
DOMAIN="nimail.cn"
UA="Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36"

INTERVAL=6; LIFETIME=600; ONCE=0; CODE_MODE=0; DESTROY=0; CUSTOM_RE=0
CODE_RE='[0-9]{4,8}'
MAIL=""; SAVE_DIR=""; RANDOM_MAIL=0

usage() { cat <<EOF
用法: ${0##*/} [选项]   (NiMail 十分钟临时邮箱)
  -m NAME   邮箱前缀或完整地址 (默认随机 8 位)
  -i SEC    轮询间隔秒数 (默认 6)
  -t SEC    监听时长秒数 (默认 600, 0=不限)
  -c        验证码模式: 自动提取验证码, stdout 只输出验证码
  -r RE     自定义验证码正则 (覆盖默认启发式规则)
  -o DIR    邮件保存目录 (默认 \${TMPDIR:-/tmp}/nimail/<前缀>)
  -1        只查一次就退出 (配合 -m 复用邮箱, 适合 cron)
  -x        退出时销毁该邮箱
  -h        帮助
示例:
  ${0##*/}                    # 随机邮箱, 监听 10 分钟
  ${0##*/} -c                 # 等验证码, 拿到即退出
  code=\$(${0##*/} -c -t 120)  # 脚本里取验证码
  ${0##*/} -m abc123 -1       # 复用 abc123@nimail.cn 查一次
EOF
}

while getopts "m:i:t:r:o:c1xh" opt; do
  case "$opt" in
    m) MAIL=$OPTARG ;;
    i) INTERVAL=$OPTARG ;;
    t) LIFETIME=$OPTARG ;;
    r) CODE_RE=$OPTARG; CUSTOM_RE=1 ;;
    o) SAVE_DIR=$OPTARG ;;
    c) CODE_MODE=1 ;;
    1) ONCE=1 ;;
    x) DESTROY=1 ;;
    h) usage; exit 0 ;;
    *) usage >&2; exit 1 ;;
  esac
done

for dep in curl jq sed grep tr; do
  command -v "$dep" >/dev/null 2>&1 || { echo "缺少依赖: $dep (Termux: pkg install $dep)" >&2; exit 1; }
done

if [[ -t 1 ]]; then G=$'\e[32m' Y=$'\e[33m' B=$'\e[36m' N=$'\e[0m'; else G=""; Y=""; B=""; N=""; fi

now_ms() { local t; t=$(date +%s%3N 2>/dev/null)
  [[ -z $t || $t == *N* ]] && t=$(( $(date +%s) * 1000 )); printf '%s' "$t"; }

api() { local ep=$1; shift
  curl -sS --max-time 20 "$API/$ep" \
    -H 'accept: application/json' -H 'accept-language: zh-CN' \
    -H 'origin: https://www.nimail.cn' -H 'referer: https://www.nimail.cn/' \
    -A "$UA" "$@" 2>/dev/null; }

ok() { [[ "$(jq -r '(.success|tostring)' <<<"$1" 2>/dev/null)" == "true" ]]; }

# HTML -> 纯文本 (去 style/script/标签, 解码常见实体和 &#数字; 中文实体)
html2text() {
  local t ent num ch
  t=$(tr '\r\n' '  ' | sed -E \
        -e 's/<(style|script)[^>]*>[^<]*<\/(style|script)>/ /gI' \
        -e 's/<br[^>]*>/\n/gI' \
        -e 's/<\/(p|div|tr|li|h[1-6])>/\n/gI' \
        -e 's/<[^>]*>//g' \
        -e 's/&nbsp;/ /g' -e 's/&lt;/</g' -e 's/&gt;/>/g' \
        -e 's/&quot;/"/g' -e 's/&amp;/\&/g')
  while [[ $t =~ \&\#([xX][0-9a-fA-F]+|[0-9]+)\; ]]; do
    ent=${BASH_REMATCH[0]}; num=${BASH_REMATCH[1]}; ch=""
    if [[ $num == [xX]* ]]; then num=$((16#${num:1})); else num=$((10#$num)); fi
    if (( num > 0xFFFF )); then printf -v ch '%b' "\\U$(printf '%08x' "$num")"
    else printf -v ch '%b' "\\u$(printf '%04x' "$num")"; fi
    t=${t//"$ent"/$ch}
  done
  printf '%s\n' "$t" | sed -E 's/[ \t]+/ /g; s/^ //; s/ $//' | grep -v '^$'
}

# 取邮件正文: 优先 viewmail 接口, 失败则抓 raw-html 页面
get_body() { local id=$1 r h
  r=$(api viewmail --data-urlencode "mail=$id" --data-urlencode "to=$MAIL" -d "_=$(now_ms)")
  h=$(jq -r 'if (.success|tostring)=="true" then (.mail // empty) else empty end' <<<"$r" 2>/dev/null)
  [[ -z $h ]] && h=$(curl -sS --max-time 20 -A "$UA" -H 'referer: https://www.nimail.cn/' \
                     "$API/raw-html/$MAIL/$id" 2>/dev/null)
  printf '%s' "$h"; }

# 验证码提取: 关键词优先 -> 6位独立数字 -> 用户/默认正则兜底
extract_code() { local t=$1 c=""
  if (( CUSTOM_RE )); then printf '%s' "$t" | grep -oE "$CODE_RE" | head -n1; return; fi
  c=$(printf '%s' "$t" | grep -oiE '(验证码|校验码|动态码|verification code|code|otp)[^0-9]{0,20}[0-9]{4,8}([^0-9]|$)' | grep -oE '[0-9]{4,8}' | head -n1)
  [[ -z $c ]] && c=$(printf '%s' "$t" | grep -oE '(^|[^0-9])[0-9]{4,8}[^0-9]{0,12}(验证码|校验码)' | grep -oE '[0-9]{4,8}' | head -n1)
  [[ -z $c ]] && c=$(printf '%s' "$t" | grep -oE '(^|[^0-9])[0-9]{6}([^0-9]|$)' | grep -oE '[0-9]{6}' | head -n1)
  [[ -z $c ]] && c=$(printf '%s' "$t" | grep -oE "(^|[^0-9])$CODE_RE([^0-9]|$)" | grep -oE "$CODE_RE" | head -n1)
  printf '%s' "$c"; }

# ---------- 申请邮箱 ----------
if [[ -z $MAIL ]]; then RANDOM_MAIL=1; MAIL="$(tr -dc 'a-z0-9' </dev/urandom | head -c 8)@$DOMAIN"; fi
[[ $MAIL == *@* ]] || MAIL="$MAIL@$DOMAIN"
[[ $MAIL == *"@$DOMAIN" && ${MAIL%@*} =~ ^[A-Za-z0-9._-]+$ ]] || { echo "邮箱不合法, 仅支持 @$DOMAIN" >&2; exit 1; }

resp=""
for _try in 1 2 3; do
  resp=$(api applymail --data-urlencode "mail=$MAIL")
  ok "$resp" && break
  (( RANDOM_MAIL )) && MAIL="$(tr -dc 'a-z0-9' </dev/urandom | head -c 8)@$DOMAIN" || break
done
ok "$resp" || { echo "申请邮箱失败: $(jq -r '.tips // .message // empty' <<<"$resp" 2>/dev/null)" >&2; exit 1; }

DELAY=$(jq -r '.delay // "10:00"' <<<"$resp")
SAVE_DIR=${SAVE_DIR:-${TMPDIR:-/tmp}/nimail/${MAIL%@*}}
mkdir -p "$SAVE_DIR"

if (( CODE_MODE )); then
  echo "${B}邮箱${N}: $MAIL (有效期 $DELAY, Ctrl+C 退出)" >&2
else
  echo "${B}📮 邮箱${N}: $MAIL"
  echo "${B}⏳ 有效期${N}: $DELAY | 每 ${INTERVAL}s 轮询 | 保存到 $SAVE_DIR"
  echo "   等待邮件中… Ctrl+C 退出"
fi

SEEN=$(mktemp)
cleanup() {
  rm -f "$SEEN"
  (( DESTROY )) && api destroymail --data-urlencode "mail=$MAIL" -d "_=$(now_ms)" >/dev/null
  echo "${Y}已结束。复用该邮箱: ${0##*/} -m ${MAIL%@*} -1${N}" >&2
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# ---------- 轮询收件 ----------
start=$(date +%s); last_beat=$start; got=0
while :; do
  resp=$(api getmails --data-urlencode "mail=$MAIL" -d 'time=0' -d "_=$(now_ms)")
  if ok "$resp"; then
    n=$(jq '.mail | length' <<<"$resp" 2>/dev/null); n=${n:-0}
    for ((k=0; k<n; k++)); do
      item=$(jq -c ".mail[$k]" <<<"$resp")
      id=$(jq -r '.id' <<<"$item")
      grep -qxF "$id" "$SEEN" && continue
      printf '%s\n' "$id" >>"$SEEN"
      from=$(jq -r '.from // "?"' <<<"$item")
      subj=$(jq -r '.subject // "(无主题)"' <<<"$item")
      mt=$(jq -r '.time // "?"' <<<"$item")
      na=$(jq '.attachments | length' <<<"$item")
      html=$(get_body "$id")
      printf '%s' "$html" >"$SAVE_DIR/$id.html"
      text=$(printf '%s' "$html" | html2text)
      printf '%s\n' "$text" >"$SAVE_DIR/$id.txt"
      got=$((got+1))
      if (( CODE_MODE )); then
        code=$(extract_code "$subj $text")
        if [[ -n $code ]]; then
          echo "${G}✔ 验证码来自: $from | $subj${N}" >&2
          printf '%s\n' "$code"
          exit 0
        fi
      else
        printf '%s\n' "${Y}──────── ✉ 新邮件 ────────${N}"
        printf '%s\n' "${B}发件人${N}: $from" "${B}主  题${N}: $subj" "${B}时  间${N}: $mt"
        (( na > 0 )) && printf '%s\n' "${B}附  件${N}: ${na}个 → $API/download/$MAIL/$id"
        printf '%s\n' "${B}正  文${N}: (全文 $SAVE_DIR/$id.txt)"
        printf '%s\n' "$text" | head -n 25 | sed 's/^/  /'
      fi
    done
  fi
  (( ONCE )) && break
  now=$(date +%s); elapsed=$(( now - start ))
  if (( LIFETIME > 0 && elapsed >= LIFETIME )); then
    echo "${Y}已监听 ${LIFETIME}s, 自动退出${N}" >&2; break
  fi
  if (( now - last_beat >= 30 )); then
    last_beat=$now
    if (( LIFETIME > 0 )); then echo "…等待邮件 (剩余约 $(( LIFETIME - elapsed ))s)" >&2
    else echo "…等待邮件 (已 ${elapsed}s)" >&2; fi
  fi
  sleep "$INTERVAL"
done
(( ONCE && got == 0 && ! CODE_MODE )) && echo "(收件箱为空)"
(( CODE_MODE )) && exit 2
exit 0
