#!/usr/bin/env bash
# Собирает LoopViz.app и LoopViz-<версия>-macos-arm64.dmg из готовых loopviz и ffmpeg.
# Использование: make-app.sh <loopviz> <ffmpeg> <версия> <папка-выхода>
set -euo pipefail
BIN="$1"; FFMPEG="$2"; VERSION="$3"; OUT="$(mkdir -p "$4" && cd "$4" && pwd)"
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
STAGE="$OUT/stage"; APP="$STAGE/LoopViz.app"
rm -rf "$STAGE" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 "$BIN" "$APP/Contents/MacOS/loopviz"
install -m 755 "$FFMPEG" "$APP/Contents/MacOS/ffmpeg"
sed "s/@VERSION@/$VERSION/g" "$HERE/Info.plist" > "$APP/Contents/Info.plist"
# Значок: набор размеров из 1024 px.
ICONSET="$OUT/loopviz.iconset"; rm -rf "$ICONSET"; mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$ROOT/assets/icon/loopviz-1024.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2)); sips -z $d $d "$ROOT/assets/icon/loopviz-1024.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/loopviz.icns"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"
cp "$ROOT/packaging/FFMPEG.txt" "$APP/Contents/Resources/FFMPEG.txt"
# Подписи разработчика нет: ad-hoc подпись, без неё Apple Silicon не запустит программу.
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"
ln -s /Applications "$STAGE/Applications"
DMG="$OUT/LoopViz-$VERSION-macos-arm64.dmg"
rm -f "$DMG"
hdiutil create -volname "LoopViz $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
echo "$DMG"
