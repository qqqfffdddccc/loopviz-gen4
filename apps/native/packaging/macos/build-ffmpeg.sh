#!/usr/bin/env bash
# Статический ffmpeg для LoopViz на macOS: только то, что нужно экспорту (сырые кадры и WAV на входе,
# MP4 с AAC на выходе, H.264/HEVC через VideoToolbox, программный libx264). Без автоопределения
# библиотек: в сборку не попадёт ничего из Homebrew, файл запустится на любом Mac.
# Использование: build-ffmpeg.sh <папка-сборки> → <папка-сборки>/prefix/bin/ffmpeg
set -euo pipefail
WORK="$(mkdir -p "$1" && cd "$1" && pwd)"
PREFIX="$WORK/prefix"
FFMPEG_VERSION=9.1
FFMPEG_SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
X264_COMMIT=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
JOBS="$(sysctl -n hw.ncpu)"
export MACOSX_DEPLOYMENT_TARGET=11.0
cd "$WORK"

if [ ! -d x264 ]; then
  git clone --quiet https://code.videolan.org/videolan/x264.git
fi
(cd x264 && git checkout --quiet "$X264_COMMIT" && ./configure --prefix="$PREFIX" --enable-static --enable-pic --disable-cli && make -j"$JOBS" && make install)

if [ ! -f "ffmpeg-$FFMPEG_VERSION.tar.xz" ]; then
  curl -sSL -o "ffmpeg-$FFMPEG_VERSION.tar.xz" "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
fi
echo "$FFMPEG_SHA256  ffmpeg-$FFMPEG_VERSION.tar.xz" | shasum -a 256 -c -
rm -rf "ffmpeg-$FFMPEG_VERSION" && tar -xf "ffmpeg-$FFMPEG_VERSION.tar.xz"
cd "ffmpeg-$FFMPEG_VERSION"
PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" ./configure \
  --prefix="$PREFIX" --pkg-config-flags=--static \
  --extra-cflags="-I$PREFIX/include" --extra-ldflags="-L$PREFIX/lib" \
  --enable-gpl --enable-static --disable-shared \
  --disable-doc --disable-debug --disable-ffplay --disable-ffprobe \
  --disable-autodetect --enable-videotoolbox --enable-libx264 \
  --disable-everything \
  --enable-protocol=file,pipe \
  --enable-indev=lavfi \
  --enable-demuxer=rawvideo,wav \
  --enable-decoder=rawvideo,wrapped_avframe,pcm_f32le,pcm_s16le,pcm_s24le,pcm_s32le \
  --enable-encoder=aac,libx264,h264_videotoolbox,hevc_videotoolbox,rawvideo,wrapped_avframe \
  --enable-muxer=mp4,mov,null \
  --enable-parser=h264,hevc,aac \
  --enable-bsf=h264_mp4toannexb,hevc_mp4toannexb,aac_adtstoasc,extract_extradata \
  --enable-filter=color,format,scale,aresample,aformat,anull,null,trim,atrim,setpts,asetpts
make -j"$JOBS"
make install
# Проверка: только системные библиотеки и фреймворки.
if otool -L "$PREFIX/bin/ffmpeg" | tail -n +2 | grep -v -E '^\s*(/usr/lib/|/System/Library/)'; then
  echo "ffmpeg ссылается на несистемные библиотеки" >&2
  exit 1
fi
"$PREFIX/bin/ffmpeg" -hide_banner -encoders | grep -E "videotoolbox|libx264|aac"
