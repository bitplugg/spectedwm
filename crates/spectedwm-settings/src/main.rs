//! Заглушка GUI-настроек: пока выводит справку.
//! Реальная GUI (на основе smithay layer-shell) — после подключения бэкенда.

fn main() {
    println!("spectedwm-settings: GUI-настройки появятся после подключения Wayland-бэкенда");
    println!("Доступные команды:");
    println!("  --list     — показать список ключей конфигурации");
    for arg in std::env::args().skip(1) {
        if arg == "--list" {
            println!("mod, workspaces, keybindings, autostart, bar, decorations, animations, theme");
        }
    }
}
