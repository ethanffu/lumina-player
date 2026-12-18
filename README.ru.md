# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | Русский | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player (`lumina-player`, App ID `io.github.ethanffu.LuminaPlayer`) — быстрый нативный
кроссплатформенный медиаплеер, созданный на **Rust**, **GPUI 0.3** и **libmpv**.

## Статус платформ

- **Linux** — готовая десктопная цель (MVP; Wayland + X11): аппаратное декодирование, интеграция с рабочим столом через MPRIS2, системный трей, уведомления и четыре формата пакетов ([packaging](docs/PACKAGING.md)).
- **Windows** — в работе: проверка компиляции workspace выполняется в CI; модули платформы и подключение к общему мосту находятся в разработке, но упаковка и проверка на устройствах ещё ожидаются ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — в работе: проверка компиляции workspace и headless-тесты программного рендерера выполняются в CI; модули платформы и подключение к общему мосту находятся в разработке, но проверка на устройствах, упаковка и подпись ещё запланированы ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — в работе: оболочка ArkUI Stage и crates AVPlayer/bridge с проверкой компиляции OHOS в CI; упаковка HAP отложена ([ohos/README.md](ohos/README.md)).

## Основные возможности

- **Видео и воспроизведение**: GPU-конвейер EGL/OpenGL с программным резервным путём, переключение на лету между VA-API, NVDEC, Vulkan Video и программным декодированием, миниатюры при наведении на полосу перемотки, тональное отображение HDR, шейдеры GLSL, покадровое перемещение, скриншоты и экспорт клипов/GIF/WebP.
- **Субтитры и учебные инструменты**: автоматический поиск внешних субтитров, извлечение встроенных субтитров, двойные субтитры, изменение стилей на лету, запись задержек обратно, поиск по транскриптам, повтор фраз, онлайн-поиск субтитров и локальный danmaku.
- **Аудиофильский звук**: изменение скорости с сохранением высоты тона, 10-полосный ISO-эквалайзер, ReplayGain/нормализация громкости, воспроизведение без пауз, кроссфейд, смена устройства вывода, листы CUE, синхронизированные тексты LRC и визуализатор в реальном времени.
- **Медиатека и рабочий стол**: медиатека на SQLite с отслеживанием папок, тегами, избранным, историей, продолжением, закладками и профилями воспроизведения; MPRIS2, трей, уведомления, IPC для одного экземпляра, Mini Player, палитра команд и интерфейс English / 简体中文.

Полная справочная информация о функциях — в [docs/FEATURES.md](docs/FEATURES.md), сочетания клавиш и параметры CLI — в [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md), а `config.toml` и каталоги данных — в [docs/CONFIGURATION.md](docs/CONFIGURATION.md).

## Сборка и запуск (Linux)

Требуются Rust 1.100+ (MSRV 1.100; edition 2024), `cargo` и системные библиотеки Linux для GPUI, libmpv и интеграции с рабочим столом (полные списки пакетов для Arch/Debian/Fedora — в [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # или: cargo run --release --locked -- [MEDIA...]
```

Параметры CLI смотрите в `lumina-player --help`, принудительный программный рендерер включается через `LUMINA_RENDERER=sw` или `--software-render`, а тесты запускаются командой `cargo test --workspace --locked`. Информация об упаковке, проверке и настройке платформ — в [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) и документации платформ.

## Документация

| Документ | Содержание |
| :--- | :--- |
| [Архитектура](docs/ARCHITECTURE.md) | Структура workspace, граница слоёв, видеоконвейер, контракты платформ, дорожная карта |
| [Возможности](docs/FEATURES.md) | Полный справочник функций, аудиодвижок, инструменты субтитров, медиатека, настройки |
| [Конфигурация](docs/CONFIGURATION.md) | Справочник по `config.toml` и каталогам данных |
| [Клавиши и CLI](docs/KEYBINDINGS.md) | Все сочетания клавиш, параметры CLI и переменные окружения |
| [Тестирование](docs/TESTING.md) | Автоматические тесты и ручной чек-лист для Linux Wayland |
| [Владение](docs/OWNERSHIP.md) | Владельцы путей и кроссплатформенные контракты интерфейсов |
| [Упаковка](docs/PACKAGING.md) | Форматы пакетов Linux, проверка артефактов, заметки о glibc/CI, соблюдение лицензий |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | Статус платформ, контракты и планы |
| [Участие](CONTRIBUTING.md) · [Изменения](CHANGELOG.md) · [Безопасность](SECURITY.md) | Процесс участия, история версий и сообщения об уязвимостях |

## Участие и лицензия

Мы приветствуем вклад, сообщения об ошибках и предложения функций; перед участием ознакомьтесь
с [CONTRIBUTING.md](CONTRIBUTING.md) и [SECURITY.md](SECURITY.md).

Apache License 2.0 — см. [LICENSE](LICENSE) и [NOTICE](NOTICE). Lumina Player динамически
связывается с `libmpv.so.2` под LGPL-2.1-or-later; подробности — в разделе
[соблюдение лицензий](docs/PACKAGING.md#license-compliance).
