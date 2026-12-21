//! Конфигурация spectedwm на Lua.
//!
//! Формат (пример из `config/default.lua`):
//! ```lua
//! spectedwm = {
//!   mod = "Super",
//!   workspaces = 10,
//!   keybindings = { ["Super+Return"] = "spawn alacritty" },
//!   autostart = {"waybar"},
//!   bar = { enabled = true, position = "top" },
//!   decorations = { borders = true, rounded_corners = true, shadows = true, floating_titles = false },
//!   animations = true,
//!   theme = "dark",
//! }
//! ```

use mlua::{Lua, Table};
use std::collections::HashMap;
use std::path::Path;

/// Ошибка загрузки конфига.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Lua error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("не удалось прочитать файл: {0}")]
    Io(#[from] std::io::Error),
    #[error("в конфиге нет таблицы spectedwm")]
    NoTable,
    #[error("неверный тип значения для {0}")]
    BadType(String),
}

/// Тема оформления.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub background: String,
    pub foreground: String,
    pub active_border: String,
    pub inactive_border: String,
    pub accent: String,
}

/// Параметры панели.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarConfig {
    pub enabled: bool,
    pub position: String,
    pub status_command: Option<String>,
}

/// Оформление окон.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decorations {
    pub borders: bool,
    pub rounded_corners: bool,
    pub shadows: bool,
    pub floating_titles: bool,
}

/// Конфиг спектедwm.
#[derive(Debug, Clone)]
pub struct Config {
    pub mod_key: String,
    pub workspaces: usize,
    pub keybindings: HashMap<String, String>,
    pub autostart: Vec<String>,
    pub bar: BarConfig,
    pub decorations: Decorations,
    pub animations: bool,
    pub theme: String,
    pub ipc_socket: String,
    pub enable_repl: bool,
    pub enable_hot_reload: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mod_key: "Super".into(),
            workspaces: 10,
            keybindings: HashMap::new(),
            autostart: Vec::new(),
            bar: BarConfig {
                enabled: true,
                position: "top".into(),
                status_command: None,
            },
            decorations: Decorations {
                borders: true,
                rounded_corners: true,
                shadows: true,
                floating_titles: false,
            },
            animations: true,
            theme: "dark".into(),
            ipc_socket: String::new(),
            enable_repl: true,
            enable_hot_reload: true,
        }
    }
}

impl Config {
    /// Загрузить конфиг из файла.
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
        let src = std::fs::read_to_string(path)?;
        Self::load_str(&src)
    }

    /// Загрузить конфиг из строки Lua.
    pub fn load_str(src: &str) -> Result<Self, ConfigError> {
        let lua = Lua::new();
        lua.load(src).eval::<()>()?;
        let globals = lua.globals();
        let table: Table = globals.get("spectedwm")?;
        Self::from_table(&table)
    }

    /// Построить конфиг из Lua-таблицы `spectedwm`.
    pub fn from_table(table: &Table) -> Result<Self, ConfigError> {
        let mod_key = opt_string(table, "mod", "Super");
        let workspaces = opt_usize(table, "workspaces", 10);
        let keybindings = opt_keybindings(table)?;
        let autostart = opt_string_vec(table, "autostart", Vec::new());
        let bar = opt_bar(table);
        let decorations = opt_decorations(table);
        let animations = opt_bool(table, "animations", true);
        let theme = opt_string(table, "theme", "dark");
        let ipc_socket = opt_string(table, "ipc_socket", "");
        let enable_repl = opt_bool(table, "enable_repl", true);
        let enable_hot_reload = opt_bool(table, "enable_hot_reload", true);

        Ok(Self {
            mod_key,
            workspaces,
            keybindings,
            autostart,
            bar,
            decorations,
            animations,
            theme,
            ipc_socket,
            enable_repl,
            enable_hot_reload,
        })
    }

    /// Имя темы из таблицы тем (если `themes` задан).
    pub fn theme(&self) -> Theme {
        match self.theme.as_str() {
            "light" => Theme {
                name: "light".into(),
                background: "#eeeeee".into(),
                foreground: "#111111".into(),
                active_border: "#1a73e8".into(),
                inactive_border: "#bbbbbb".into(),
                accent: "#1a73e8".into(),
            },
            _ => Theme {
                name: "dark".into(),
                background: "#1e1e2e".into(),
                foreground: "#cdd6f4".into(),
                active_border: "#89b4fa".into(),
                inactive_border: "#45475a".into(),
                accent: "#89b4fa".into(),
            },
        }
    }
}

fn opt_string(table: &Table, key: &str, default: &str) -> String {
    table.get::<String>(key).unwrap_or_else(|_| default.to_string())
}

fn opt_bool(table: &Table, key: &str, default: bool) -> bool {
    table.get::<bool>(key).unwrap_or(default)
}

fn opt_usize(table: &Table, key: &str, default: usize) -> usize {
    table.get::<i64>(key).unwrap_or(default as i64) as usize
}

fn opt_keybindings(table: &Table) -> Result<HashMap<String, String>, ConfigError> {
    let mut map = HashMap::new();
    if let Ok(kb) = table.get::<Table>("keybindings") {
        let iter = kb.pairs::<String, String>();
        for item in iter {
            let (k, v) = match item {
                Ok((k, v)) => (k, v),
                Err(_) => break,
            };
            map.insert(k, v);
        }
    }
    Ok(map)
}

fn opt_string_vec(table: &Table, key: &str, default: Vec<String>) -> Vec<String> {
    let mut out = default;
    if let Ok(v) = table.get::<Vec<String>>(key) {
        out = v;
    }
    out
}

fn opt_bar(table: &Table) -> BarConfig {
    let defaults = BarConfig {
        enabled: true,
        position: "top".into(),
        status_command: None,
    };
    let mut bar = defaults;
    if let Ok(t) = table.get::<Table>("bar") {
        if let Ok(enabled) = t.get::<bool>("enabled") {
            bar.enabled = enabled;
        }
        if let Ok(pos) = t.get::<String>("position") {
            bar.position = pos;
        }
        if let Ok(cmd) = t.get::<String>("status_command") {
            bar.status_command = Some(cmd);
        }
    }
    bar
}

fn opt_decorations(table: &Table) -> Decorations {
    let defaults = Decorations {
        borders: true,
        rounded_corners: true,
        shadows: true,
        floating_titles: false,
    };
    let mut d = defaults;
    if let Ok(t) = table.get::<Table>("decorations") {
        if let Ok(b) = t.get::<bool>("borders") {
            d.borders = b;
        }
        if let Ok(b) = t.get::<bool>("rounded_corners") {
            d.rounded_corners = b;
        }
        if let Ok(b) = t.get::<bool>("shadows") {
            d.shadows = b;
        }
        if let Ok(b) = t.get::<bool>("floating_titles") {
            d.floating_titles = b;
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_default_config() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/default.lua")).unwrap();
        let c = Config::load_str(&src).unwrap();
        assert_eq!(c.mod_key, "Super");
        assert!(c.keybindings.contains_key("Super+Return"));
        assert!(c.bar.enabled);
        assert!(c.decorations.borders);
    }
}
