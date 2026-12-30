# NextCraft

Лаунчер Minecraft и собственный воксельный движок. Русскоязычный интерфейс,
изолированные профили игроков, каталоги модов, ресурспаков и шейдеров с
Modrinth, управление сборками и мирами.

## Скачать

Готовый установщик для Windows — на странице
[Releases](https://github.com/VladislavDelon/NextCraft/releases).
Скачай `NextCraft Launcher_x64-setup.exe` и установи. Установленный лаунчер
сам проверяет обновления и предлагает их установить.

Все игровые данные (версии Minecraft, Java, моды, миры) лежат в папке `data`
рядом с программой — лаунчер portable, папку можно переносить на другой диск
или компьютер.

## Сборка из исходников

Требования: Windows, Node.js 20+, Rust (stable), JDK 21 для части движка.

```powershell
cd NextCraft
.\build-launcher.ps1              # portable exe + установщик NSIS
.\build-launcher.ps1 -NoInstaller # только portable exe (быстрее)
```

Готовый лаунчер: `NextCraft/launcher/src-tauri/target/release/nextcraft-launcher.exe`.

## Структура

- `NextCraft/launcher/` — лаунчер (Tauri 2, React + TypeScript, бэкенд на Rust)
- `NextCraft/engine/` — собственный воксельный движок (Rust, wgpu)
- `NextCraft/bridge/` — мост Java ↔ Rust (JNI)
- `NextCraft/compatibility/` — модуль NeoForge для Minecraft 1.21.1

Подробности по движку и мосту: `NextCraft/AGENTS.md`.

## Релизы и обновления

Релиз собирается автоматически (GitHub Actions) при пуше тега вида `v0.2.0`.
Лаунчер проверяет `latest.json` в последнем релизе и предлагает обновление.
Артефакты подписываются ключом, публичная часть которого встроена в лаунчер —
обновление без подписи не установится.
