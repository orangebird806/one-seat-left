#!/bin/sh
set -eu
cd -- "$(dirname -- "$0")"
export BIND_ADDR="${BIND_ADDR:-127.0.0.1:3000}"
export DATA_DIR="${DATA_DIR:-data}"
export WEB_DIR="${WEB_DIR:-web/dist}"
printf '出包魔法师 · 星塔之夜 v2.0.1 · © 2026 orangebird\nhttp://%s/\n按 Ctrl+C 停止服务器。\n' "$BIND_ADDR"
exec ./magician-server
