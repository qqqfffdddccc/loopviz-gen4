#!/bin/sh
# Сборка встроенных модулей: каждый builtin-src/<id>.ts -> builtin/<id>/index.js (один ES-модуль).
# Манифесты лежат в builtin/<id>/manifest.json. Запускать из apps/native после правки builtin-src.
set -e
cd "$(dirname "$0")"
for src in builtin-src/*.ts; do
  id=$(basename "$src" .ts)
  case "$id" in common|*.d) continue ;; esac
  mkdir -p "builtin/$id"
  bun build "$src" --outfile "builtin/$id/index.js" --format esm --target browser >/dev/null
  echo "builtin/$id/index.js"
done
