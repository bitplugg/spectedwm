# Roadmap spectedwm

## Фаза 0 — каркас (завершён)

- [x] Workspace на Rust (`spectedwm-core`): окна, тайлинг-дерево (сплиты), фокус,
      перемещения, плавающие окна.
- [x] Lua-конфиг (`spectedwm-config`) с ключами, темами, autostart.
- [x] IPC-сокет + REPL (`spectedwm-ipc`): `focus`, `move`, `workspace`, `spawn`,
      `toggle-floating`, `quit`, `reload`, `status`.
- [x] Конвертер i3/sway (`spectedwm-porter`).
- [x] Заглушки бара, лаунчера, настроек.

## Фаза 1 — Wayland-бэкенд на Smithay

- [x] Подключение Smithay: каркас (сессия, приём клиентов, dispatch).
- [x] xdg_wm_base / xdg_shell, shm, буферы (handler-инфраструктура).
- [x] Живой hot reload конфига (проверка mtime, перечитывание).
- [x] Рендеринг окон (GL через winit/GlesRenderer, отправка frame-колбэков).
- [x] Ввод: клавиатура и мышь из seat (keyboard.input, pointer → фокус окна).
- [x] Интеграция с core: xdg_toplevel → окно в WmState (spawn/remove),
      title/app_id из xdg_toplevel (title_changed/app_id_changed).
- [x] Pointer: hit-testing по раскладке workspace (фокус окна под курсором).
- [x] Плавающие окна: move/resize_request от клиента + drag/resize мышью,
      дефолтная центрированная геометрия, рендер окон по их позициям.
- [x] Maximize/fullscreen-запросы клиентов (запоминание/восстановление rect).
- [x] Рендер бара поверх Wayland: поддержка wlr-layer-shell в бэкенде
      (layer-map, exclusive-зона → рабочая зона тайлинга, порядок слоёв
      при рендере, ввод на layer-поверхности) + собственный бар
      `spectedwm-bar` как Wayland-клиент (layer-surface, shm-буферы,
      текст через fontdue, статус по IPC).
- [x] GUI-настройки на основе Smithay (Arc<RwLock<Config>>, IPC config get/set, spectedwm-settings GUI на layer-shell с раскладками, темами, границами, анимациями)

## Фаза 2 — фичи

- [ ] Жесты тачпада, кастомные жесты.
- [ ] Уведомления (notify-сервер).
- [ ] Скриншотер.
- [ ] Буфер обмена с историей.
- [ ] Модули звука/яркости (pipewire/brightnessctl).
- [ ] Блокировка экрана (swaylock-интеграция).
- [ ] Полная поддержка нескольких мониторов (hotplug).
- [ ] Документация: сайт через GitHub Pages, man-страницы.

## Фаза 3 — тесты и пакеты

- [x] Юнит-тесты для layout/workspace (есть, 21 штук).
- [ ] e2e-тесты в VM (загрузка, окна, хоткеи).
- [ ] Релизы + пакеты (deb/rpm).
