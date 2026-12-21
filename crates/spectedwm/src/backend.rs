//! Заглушка Wayland-бэкенда.
//! TODO: подключить Smithay (smithay crate) и реализовать композитинг.

use spectedwm_config::Config;

pub fn run(_config: &Config) {
    eprintln!("TODO: подключение Smithay Wayland-бэкенда");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
