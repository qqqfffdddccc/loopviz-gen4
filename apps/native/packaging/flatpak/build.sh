#!/usr/bin/env bash
# Собирает Flatpak LoopViz и ставит его для текущего пользователя; с --bundle ещё пишет loopviz.flatpak.
# Нужны flatpak и org.flatpak.Builder (или flatpak-builder), остальное ставится из Flathub само.
set -euo pipefail
cd "$(dirname "$0")"
ID=io.github.qqqfffdddccc.LoopViz
if command -v flatpak-builder >/dev/null; then
  BUILDER=(flatpak-builder)
else
  BUILDER=(flatpak run --filesystem="$(cd ../.. && pwd)" org.flatpak.Builder)
fi
"${BUILDER[@]}" --user --install-deps-from=flathub --force-clean --repo=repo --install build-dir "$ID.yml"
if [[ "${1:-}" == "--bundle" ]]; then
  flatpak build-bundle repo loopviz.flatpak "$ID" --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
  echo "loopviz.flatpak готов"
fi
echo "Запуск: flatpak run $ID"
