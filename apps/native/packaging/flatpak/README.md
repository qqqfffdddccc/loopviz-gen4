# Flatpak

Пакет для Linux. Внутри своя сборка ffmpeg, так что экспорт работает сразу после установки.

```bash
./build.sh            # собрать и установить для текущего пользователя
./build.sh --bundle   # то же и файл loopviz.flatpak для передачи
flatpak run io.github.qqqfffdddccc.LoopViz
```

Нужен `flatpak` и сборщик: `flatpak install flathub org.flatpak.Builder` (или пакет `flatpak-builder` из дистрибутива). SDK 26.08 и расширение Rust сборщик ставит из Flathub сам. Первая сборка занимает несколько минут, повторные быстрее: модули ffmpeg и x264 берутся из кеша `.flatpak-builder/`.

Установка из файла на другой машине:

```bash
flatpak install --user loopviz.flatpak
```

## Что внутри

| Модуль | Зачем |
| --- | --- |
| nv-codec-headers | заголовки NVENC; сам драйвер NVIDIA приходит расширением `org.freedesktop.Platform.GL.nvidia-*` |
| x264 | программный H.264, если аппаратного кодировщика нет |
| ffmpeg 9.1 | только то, что нужно экспорту: сырые кадры и WAV на входе, MP4 с AAC на выходе, NVENC, VA-API, libx264 (около 10 МБ вместо 80+) |
| loopviz | программа; крейты собираются офлайн из `cargo-sources.json` |

VA-API работает через драйверы из расширений `org.freedesktop.Platform.VAAPI.*`: Intel ставится вместе с рантаймом, у AMD драйвер есть в самом рантайме (mesa).

Права: Wayland и X11, звук, GPU (`--device=dri`), чтение домашней папки (перетаскивание файлов в окно), запись в «Видео». Открытие и сохранение файлов идут через портал. Данные приложения лежат в `~/.var/app/io.github.qqqfffdddccc.LoopViz/data/LoopViz-native/`.

## Обновление зависимостей

После изменения `Cargo.lock` пересоздайте `cargo-sources.json` ([flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo)):

```bash
uv run --script flatpak-cargo-generator.py ../../Cargo.lock -o cargo-sources.json
```

## Лицензии

ffmpeg собран с x264, поэтому сам ffmpeg — GPL. Он лежит в пакете отдельной программой (`/app/bin/ffmpeg`), LoopViz запускает его как процесс. Для распространения нужно приложить исходники ffmpeg и x264 (ссылки и версии есть в манифесте) и выбрать лицензию самой LoopViz: в metainfo пока стоит `LicenseRef-proprietary`.
