# spectedwm

**spectedwm** — гибридный оконный менеджер для Linux (Wayland): tiling + floating на равных правах.
Написан на Rust поверх библиотеки [Smithay](https://smithay.rs/), конфигурируется на Lua
(с hot reload и REPL), поставляется со своим баром, лаунчером, настройками и конвертером
конфигов из i3/sway (`spectedwm-porter`).

## Статус

🟡 Активная разработка. В репозитории: ядро логики (окна, workspace, тайлинг-дерево),
Lua-конфиг с hot reload (проверка mtime), IPC/REPL, бар на layer-shell, лаунчер,
настроек и porter'а. Wayland-бэкенд на Smithay подключён полностью: сессия, приём клиентов, диспатч, xdg_wm_base/xdg_shell, shm, буферы, рендеринг окон (GL), ввод (клавиатура/мышь с hit-testing по геометрии окон) и интеграция с core (окна из xdg_toplevel → WmState, title/app_id, перетаскивание/ресайз плавающих окон).

## Особенности

- **Гибрид**: tiling (сплиты, как в i3) и floating — равноправные режимы, переключение по хоткею
- **Workspace**: 10 столов (1..0), `Ctrl+Super+1..0` — следующая страница (11..20, 21..30…)
- **Конфиг на Lua** + живая перезагрузка + REPL для управления работающим WM
- **Свой бар** (`spectedwm-bar`): wlr-layer-shell-клиент с own-рендерингом
  текста в shm-буфер; exclusive-зона бара автоматически вычитается из
  рабочей зоны тайлинга. Внешние бары (waybar и т.п.) тоже работают.
- **Свой лаунчер** + поддержка внешних (rofi, fuzzel…)
- **GUI-настройки** (`spectedwm-settings`): Wayland-клиент на layer-shell для
  Runtime-настроек: темы, границы окон, модификатор клавиш, workspaces,
  анимации. Управляется IPC-командами `config get` / `config set` или REPL.
- **Темы + пресеты** в настройках (рамки, закругления, тени, заголовки
  floating-окон)
- **Жесты тачпада**, включая кастомные
- **Модули** звука/яркости (pipewire/brightnessctl) + свои модули
- **spectedwm-porter** — перенос конфига из i3/sway: `spectedwm-porter config.i3 -o config.lua`
- **IPC-сокет**: внешние программы управляют WM (в духе `swaymsg`)

## Структура

```
crates/
├── spectedwm            # бинарник: запуск, IPC-сервер, REPL, бэкенд (Smithay — TODO)
├── spectedwm-core       # окна, workspace, тайлинг-дерево (сплиты), фокус
├── spectedwm-config     # Lua-конфиг, темы, hot reload
├── spectedwm-ipc        # команды WM по Unix-сокету + парсер REPL
├── spectedwm-bar        # панель (workspace, статус, часы)
├── spectedwm-launcher   # лаунчер приложений
├── spectedwm-settings   # GUI-настройки
└── spectedwm-porter     # конвертер конфигов i3/sway → spectedwm
config/
├── default.lua          # конфиг по умолчанию
└── themes/              # dark.lua, light.lua
docs/
├── DESIGN.md            # архитектура и все принятые решения
└── ROADMAP.md           # план развития
```

## Сборка

```bash
cargo build --release
cargo test
```

Запуск (пока без Wayland-бэкенда — демонстрация IPC/REPL):

```bash
cargo run -p spectedwm -- --config config/default.lua
```

## Лицензия

Apache License 2.0 — см. [LICENSE](LICENSE).

Автор: **bitplugg**.
