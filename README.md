# LytenMusic

Музыкальный плеер для Linux, macOS и Android. Ищет сразу в YouTube, SoundCloud и Spotify и сам подбирает музыку по твоим любимым песням.

![Главная](docs/images/home.png)

![Экран песни с текстом](docs/images/song.png)

## Установка

Готовые файлы лежат в [выпусках](https://github.com/Lyten02/LytenMusic/releases/latest).

- **Linux x64.** Нужны `webkit2gtk-4.1` и кодеки GStreamer (`gst-plugins-good`, `gst-libav`). Распакуй архив и запусти `./install-linux.sh`.
- **macOS, Apple Silicon.** Перенеси `LytenMusic.app` в «Программы». Приложение не заверено Apple, поэтому при первом запуске разреши его в «Системные настройки → Конфиденциальность и безопасность».
- **Android, arm64.** Открой APK и разреши установку из этого источника.

## Что здесь лежит

Готовые версии плеера. Скоро появится открытый модуль переноса плейлистов. Код самого плеера закрыт.

Об ошибках пиши в [Issues](https://github.com/Lyten02/LytenMusic/issues). Не прикладывай `spotify.json`, `genius.json` и `people.json`: в них сохранённый вход.

LytenMusic не связан с YouTube, Google, SoundCloud, Spotify, Genius и Яндексом.
