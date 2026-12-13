# YoruLUT — Real-Time Cyberpunk 3D LUT & Post-FX for Windows 11

Нативное приложение на **Rust** (Direct3D 11 + DXGI Desktop Duplication + DirectComposition + `.cube` 3D LUT + Windows Magnification Matrix), которое применяет цветокоррекцию и киберпанк-шейдеры ко **всему рабочему столу и всем окнам** в реальном времени — **без DLL-инъекций** в `explorer.exe` или `dwm.exe`.

> **EN summary:** Real-time system-wide 3D `.cube` LUT & Cyberpunk shader post-processing overlay for Windows 11 written in pure Rust (`D3D11 + DXGI Desktop Duplication + DirectComposition + WDA_EXCLUDEFROMCAPTURE`), with live Russian/English HUD, Color Lab, quality profiles, custom presets, and `.cube` export.

---

## Возможности

- **Два движка рендеринга**:
  - **`3D ШЕЙДЕР` (по умолчанию)**: захватывает экран на GPU через `IDXGIOutputDuplication`, применяет HLSL-шейдеры (`ps_bloom_extract` → `ps_bloom_blur` → `ps_composite`) и выводит поверх всех окон через `DirectComposition`. Оверлей полностью прозрачен для кликов (`WS_EX_TRANSPARENT | WS_EX_LAYERED`) и скрыт от повторного захвата через `WDA_EXCLUDEFROMCAPTURE`.
  - **`МАТРИЦА` (`Magnification.dll`)**: официальная 5×5 цветовая матрица Windows (`MagSetFullscreenColorEffect`) с нулевой задержкой и автоматической аппроксимацией любого `.cube` LUT.
- **Поддержка настоящих `.cube` 3D LUT**:
  - 6 встроенных пресетов (`33×33×33`, автоматически экспортируются в `luts/*.cube`):
    - `Edgerunners` · `Night City` · `Miku Neon` · `Blade Runner` · `Synthwave` · `Kiroshi CRT`
  - Поддержка любых сторонних `.cube` файлов из After Effects, DaVinci Resolve или Cyberpunk LUT-модов — просто положите файл в `luts/` и нажмите **«Обновить»**.
- **Создание своих пресетов и вкладка `ЦВЕТОКОР` (Color Lab)**:
  - Выбор базового LUT (или **`Нет (с нуля)`**), настройка **Тон/сила теней**, **Тон/сила светов**, **Температура**, **Оттенок (З↔П)**, **Сдвиг тона**, **Подъём чёрного**.
  - Сохранение (`+ Новый`, `Сохр.`, `Имя`, `Удал.`) в `config.toml` и запекание результата в самостоятельный файл `.cube` кнопкой **`Экспорт .cube`**.
- **Пост-эффекты и вкладка `КАЧЕСТВО`**:
  - Профили **`Эконом`** (`Bloom 1/8`, `30 FPS`), **`Баланс`** (`Bloom 1/4`, `60 FPS`), **`Ультра`** (`Bloom 1/2` + двойной проход размытия, чёткость CAS, дизеринг, `144 FPS`).
  - Настройки: **Неон-свечение (Bloom)**, **Порог свечения**, **Хроматика краёв**, **Чёткость (CAS)**, **Сглаживание градиентов (Dither)**, **Сканлайны**, **Зерно плёнки**, **Виньетка**, **Экспозиция**, **Гамма**, **Контраст**, **Сочность**, **Беречь центр UI**, **Шторка До/После**.
- **Двуязычный интерфейс (`RU / EN`)**: мгновенное переключение языка в шапке панели HUD и в трее.

---

## Горячие клавиши

| Клавиши | Действие |
|---|---|
| `Ctrl + Alt + C` | Мгновенно включить / выключить фильтр |
| `Ctrl + Alt + X` | Показать / скрыть панель управления (HUD) |
| `Ctrl + Alt + S` | Включить / выключить шторку сравнения «До / После» |
| `Ctrl + Alt + N` | Переключить следующий пресет (включая ваши `★`) |
| `Ctrl + Alt + Q` | Полностью закрыть приложение |

Управление в трее: **ЛКМ** — открыть/скрыть HUD, **ПКМ** — быстрое меню. Также закрыть всё приложение можно прямо из HUD кнопкой **`Закрыть`**.

---

## Сборка из исходников

Требования: Windows 10 (2004+) / Windows 11, [Rust](https://rustup.rs/) (MSVC toolchain) и Visual Studio Build Tools (C++).

```powershell
# Тесты (включая проверку компиляции HLSL-шейдеров через d3dcompiler_47.dll)
cargo test

# Релизная сборка
cargo build --release

# Проверка конфигурации и экспорт встроенных .cube
.\target\release\yorulut.exe --check

# Запуск
.\target\release\yorulut.exe
```

Остановить запущенный экземпляр из командной строки:
```powershell
.\target\release\yorulut.exe --quit
```

---

## Структура проекта

```text
├── src/
│   ├── main.rs           # Координатор, горячие клавиши, CLI и автозапуск
│   ├── shader_engine.rs  # D3D11 + DXGI Desktop Duplication + DirectComposition + HLSL
│   ├── matrix_engine.rs  # Windows Magnification API (5x5 матрица из 3D LUT)
│   ├── lut.rs            # Парсер/экспортёр .cube, генератор пресетов и Color Lab
│   ├── hud.rs            # Панель управления на Direct2D / DirectWrite (3 вкладки)
│   ├── prompt.rs         # Тёмное диалоговое окно ввода названия пресета
│   ├── tray.rs           # Иконка и контекстное меню в системном трее
│   ├── i18n.rs           # Локализация RU / EN
│   ├── d2d.rs            # Direct2D / LayeredCanvas утилиты
│   └── config.rs         # Конфигурация и пользовательские пресеты (config.toml)
├── luts/                 # Встроенные и пользовательские .cube файлы
├── config.toml           # Конфигурация по умолчанию
└── LICENSE               # Лицензия MIT
```

## Лицензия

Распространяется под лицензией [MIT](LICENSE).
