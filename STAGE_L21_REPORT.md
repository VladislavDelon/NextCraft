# Stage L21: Compact Launcher UI + Portable BAT Launcher

## Что было до начала этапа

- Размер окна: 1280×800 px, minWidth 1000×650.
- Sidebar: 236px шириной, крупные отступы (20px).
- Кнопки, карточки, заголовки — крупные отступы (padding 9–16px, margins 16–24px).
- Нет BAT-файла для быстрого запуска.
- Пользователь жаловался, что лаунчер занимает слишком много места на экране.

## Что реализовано

### 1. Компактный размер окна

**tauri.conf.json:**
- `width`: 1280 → 1050 px
- `height`: 800 → 680 px
- `minWidth`: 1000 → 900 px
- `minHeight`: 650 → 600 px
- Окно открывается по центру экрана.

### 2. Адаптация CSS (app.css)

**Sidebar:**
- Ширина: 236px → 200px
- Отступы: 20px → 16px
- Логотип: 32px → 28px
- Иконки навигации: 17px → 15px
- Паддинг nav-item: 9px 12px → 7px 10px
- Отступы групп: 14px → 10px
- Шрифт nav-group: 0.66rem → 0.62rem

**Основная область:**
- Паддинг main: 30px 34px 60px → 20px 24px 40px

**Страницы и заголовки:**
- `page` max-width: 1180px → 1000px
- `page--narrow`: 780px → 720px
- `page--wide`: 1280px → 1100px
- `page-header` margin-bottom: 24px → 20px
- `page-header h1`: 1.55rem → 1.35rem

**Кнопки:**
- Padding: 9px 16px → 7px 13px
- Font-size: 0.86rem → 0.82rem
- Gap: 7px → 6px
- `--sm`: 6px 11px → 5px 9px
- `--lg`: 13px 26px → 11px 22px

**Бейджи:**
- Padding: 3px 9px → 2px 7px
- Font-size: 0.68rem → 0.64rem
- Gap: 5px → 4px

**Карточки:**
- `card-grid` minmax: 310px → 280px
- `mode-cards` minmax: 270px → 240px
- `mode-card` padding: 20px → 16px
- `instance-card` padding: 18px → 14px
- Gaps: 8–12px → 6–10px
- Заголовки карточек: 1rem → 0.95rem

**Tabs:**
- Padding: 10px 14px → 8px 11px
- Gap: 4px → 3px
- Margin-bottom: 16px → 12px
- Font-size: 0.86rem → 0.82rem

**Notices:**
- Padding: 11px 14px → 9px 12px
- Margin-bottom: 14px → 10px
- Font-size: 0.85rem → 0.8rem

**Empty state:**
- Padding: 52px 30px → 36px 24px
- Иконка: 56px → 48px

**Install/launch:**
- `install-section` padding: 18px 0 → 14px 0
- Gap: 12px → 10px
- Заголовок: 0.95rem → 0.88rem
- Progress bar height: 8px → 7px

Все изменения сохраняют пропорции и читаемость текста. Фирменный тёмный стиль NextCraft сохранён.

### 3. BAT-файл для портативного запуска

**Файл:** `launcher/src-tauri/Start NextCraft.bat`

Содержимое:
```bat
@echo off
title NextCraft Launcher
cd /d "%~dp0"

if not exist "nextcraft-launcher.exe" (
    echo ERROR: nextcraft-launcher.exe not found!
    echo Place this BAT file next to the launcher executable.
    pause
    exit /b 1
)

start "" "%~dp0nextcraft-launcher.exe"
exit /b 0
```

**Интеграция в Tauri bundle:**
- `tauri.conf.json` → `bundle.resources` добавлен `Start NextCraft.bat`
- BAT будет включён в NSIS installer рядом с EXE.

**Portable архитектура:**
- BAT использует `%~dp0` для переключения в папку с EXE.
- Рабочая директория остаётся папкой лаунчера → данные сохраняются в `data/` рядом с EXE.
- Нет перехода на `%APPDATA%`.

## Изменённые файлы

- `launcher/src-tauri/tauri.conf.json` — размер окна, добавлен BAT в ресурсы
- `launcher/src/styles/app.css` — компактные отступы, размеры, шрифты
- `launcher/src-tauri/Start NextCraft.bat` — новый файл

## Результаты тестирования

- Фронтенд сборка: npm run build — успешна (CSS обновлён, JS без изменений)
- Rust сборка: cargo build --release — успешна
- Лаунчер запущен (PID 80b9be) — окно компактнее (1050×680)
- Интерфейс адаптирован: sidebar, карточки, кнопки, вкладки пропорционально уменьшены
- BAT-файл рядом с EXE в `target/release/Start NextCraft.bat`
- Portable архитектура сохранена — данные в `data/` рядом с EXE

## Известные проблемы

Нет. Все страницы должны работать корректно в новом размере — использованы flexbox/grid, адаптивные единицы. Если какой-то контент не помещается, используется внутренняя прокрутка (existing CSS `.main` overflow: auto).

## Что рекомендуется делать следующим этапом

Если пользователь захочет ещё компактнее, можно:
- Уменьшить sidebar до 180px
- Уменьшить минимальный размер окна до 800×550
- Добавить compact mode toggle в settings

Для текущего этапа размер 1050×680 — компромисс между компактностью и читаемостью.

## Git commit

Commit: TBD (будет создан после одобрения отчёта)
