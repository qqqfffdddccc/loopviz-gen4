Нативная версия LoopViz: ролик 9:16 из музыкального лупа и его MIDI. Интерфейс на iced, рендер на wgpu, моды на JavaScript, экспорт MP4 через встроенный ffmpeg с аппаратным кодированием.

## Скачать

| Система | Файл | Как поставить |
| --- | --- | --- |
| Windows 10/11, x64 | `LoopViz-…-windows-x64.zip` | Распакуйте и запустите `loopviz.exe` |
| macOS 11+, Apple Silicon | `LoopViz-…-macos-arm64.dmg` | Откройте образ и перетащите LoopViz в «Программы» |
| Linux, x86_64 | `LoopViz-…-linux-x86_64.flatpak` | `flatpak install --user LoopViz-…-linux-x86_64.flatpak` |

## Сборки без цифровой подписи

- **Windows** может показать «Windows защитила ваш компьютер»: «Подробнее» → «Выполнить в любом случае».
- **macOS** при первом запуске скажет, что не может проверить разработчика. Откройте «Системные настройки» → «Конфиденциальность и безопасность» → «Всё равно открыть». Или в Терминале: `xattr -dr com.apple.quarantine /Applications/LoopViz.app`.

## Что нужно

- Видеокарта с Vulkan, DirectX 12 или Metal.
- Аппаратное кодирование: NVENC, AMF, Quick Sync, Media Foundation (Windows), VideoToolbox (macOS), VA-API и NVENC (Linux). Без него экспорт идёт через libx264, медленнее.

## Лицензия

LoopViz — GNU GPL версии 3. Встроенный ffmpeg — отдельная программа под GNU GPL; откуда взять его исходники, написано в `FFMPEG.txt` рядом с программой.

Сборки Windows и macOS сделаны на GitHub Actions и на этих системах вручную не проверялись. Если что-то не работает, напишите в Issues.
