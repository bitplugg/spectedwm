//! Команды IPC для spectedwm.
//!
//! Команды: `{"cmd":"focus","dir":"left"}` и т.п. (JSON), а также
//! короткая форма для REPL: `focus left`, `workspace 3`, `spawn xterm` и т.п.

use serde::{Deserialize, Serialize};
use spectedwm_core::{layout::Dir, WmState};

/// Ошибка разбора команды.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("неизвестная команда: {0}")]
    Unknown(String),
    #[error("неверный аргумент: {0}")]
    BadArg(String),
}

/// Статус и данные WM для IPC.
fn status_data(state: &WmState) -> serde_json::Value {
    let ws = state.current();
    let (current, windows) = match ws {
        Some(w) => (w.index, w.tree.windows().len() + w.floating.len()),
        None => (0, 0),
    };
    serde_json::json!({ "current": current, "windows": windows })
}

/// Команда WM.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// `focus left|right|up|down`
    Focus { dir: String },
    /// `move left|right|up|down`
    Move { dir: String },
    /// `workspace <n>` (0 = последний в текущей странице)
    Workspace { id: i64 },
    /// `spawn <команда>`
    Spawn { program: String },
    /// `toggle-floating`
    ToggleFloating,
    /// `quit`
    Quit,
    /// `config` settings (get/set/reload)
    Config,
    /// `reload`
    Reload,
    /// `status`
    Status,
    /// `copy <текст>` — скопировать текст в буфер обмена.
    Copy { text: String },
    /// `paste` — вставить текст из буфера обмена.
    Paste,
    /// `notify <summary> <body> <timeout_ms>` — показать системное уведомление.
    Notify { summary: String, body: String, timeout: u32 },
    /// `screenshot <region>` — сделать скриншот. region: "full" или "x y w h".
    Screenshot { region: String },
}

/// Парсинг короткой строки (REPL).
pub fn parse_line(line: &str) -> Result<Command, IpcError> {
    let line = line.trim();
    if line.is_empty() {
        return Err(IpcError::Unknown("пустая строка".into()));
    }
    let mut parts = line.split_whitespace();
    let head = parts.next().unwrap_or("");
    match head {
        "focus" => {
            let dir = parts.next().ok_or(IpcError::BadArg("focus: нужен dir".into()))?;
            Ok(Command::Focus {
                dir: dir.to_string(),
            })
        }
        "move" => {
            let dir = parts.next().ok_or(IpcError::BadArg("move: нужен dir".into()))?;
            Ok(Command::Move { dir: dir.to_string() })
        }
        "workspace" => {
            let id = parts.next().ok_or(IpcError::BadArg("workspace: нужен id".into()))?;
            let id: i64 = id.parse().map_err(|_| IpcError::BadArg(format!("workspace: id={id}")))?;
            Ok(Command::Workspace { id })
        }
        "spawn" => {
            let program = parts.next().ok_or(IpcError::BadArg("spawn: нужна программа".into()))?;
            Ok(Command::Spawn {
                program: program.to_string(),
            })
        }
        "toggle-floating" => Ok(Command::ToggleFloating),
        "config" => Ok(Command::Config),
        "paste" => Ok(Command::Paste),
        "notify" => Ok(Command::Notify {
            summary: parts.next().unwrap_or("").to_string(),
            body: parts.next().unwrap_or("").to_string(),
            timeout: parts.next().and_then(|t| t.parse().ok()).unwrap_or(5000),
        }),
        "screenshot" => Ok(Command::Screenshot {
            region: parts.next().unwrap_or("full").to_string(),
        }),
        "quit" => Ok(Command::Quit),
        "reload" => Ok(Command::Reload),
        "status" => Ok(Command::Status),
        _ => Err(IpcError::Unknown(line.to_string())),
    }
}

/// Преобразование имени направления в Dir.
pub fn dir_from_str(s: &str) -> Result<Dir, IpcError> {
    match s {
        "left" => Ok(Dir::Left),
        "right" => Ok(Dir::Right),
        "up" => Ok(Dir::Up),
        "down" => Ok(Dir::Down),
        _ => Err(IpcError::BadArg(format!("неизвестное направление: {s}"))),
    }
}

/// Выполнение команды по состоянию WM.
pub fn execute(cmd: &Command, state: &mut WmState) -> Result<ExecOut, IpcError> {
    match cmd {
        Command::Focus { dir } => {
            let dir = dir_from_str(dir)?;
            state.focus_dir(dir);
            Ok(ExecOut::Ok)
        }
        Command::Move { dir } => {
            let dir = dir_from_str(dir)?;
            state.move_dir(dir);
            Ok(ExecOut::Ok)
        }
        Command::Workspace { id } => {
            state.goto(*id as usize);
            Ok(ExecOut::Ok)
        }
        Command::Spawn { program } => {
            state.spawn(program);
            Ok(ExecOut::Ok)
        }
        Command::ToggleFloating => {
            state.toggle_floating_focused();
            Ok(ExecOut::Ok)
        }
        Command::Quit => Ok(ExecOut::Quit),
        Command::Reload => Ok(ExecOut::Ok),
        Command::Config => {
            Ok(ExecOut::Status(status_data(state)))
        }
        Command::Copy { text } => {
            // TODO: интеграция с smithay seat_data для clipboard
            // Пока что командуAccepted, текст сохраняется в WM-state позже
            Ok(ExecOut::Ok)
        }
        Command::Paste => {
            // TODO: вернуть текст из буфера обмена через smithay
            Ok(ExecOut::Ok)
        }
        Command::Notify { summary, body, timeout } => {
            // TODO: интеграция с libnotify
            let _ = (summary, body, timeout);
            Ok(ExecOut::Ok)
        }
        Command::Screenshot { region } => {
            // TODO: интеграция с smithay backend для захвата экрана
            let _ = (region, state);
            Ok(ExecOut::Ok)
        }
        Command::Status => {
            let ws = state.current();
            let (current, windows) = match ws {
                Some(w) => (w.index, w.tree.windows().len() + w.floating.len()),
                None => (0, 0),
            };
            let data = serde_json::json!({ "current": current, "windows": windows });
            Ok(ExecOut::Status(data))
        }
    }
}

/// Результат выполнения команды.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", content = "data")]
pub enum ExecOut {
    Ok,
    Quit,
    Status(serde_json::Value),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_short_line() {
        match parse_line("focus left").unwrap() {
            Command::Focus { dir } => assert_eq!(dir, "left"),
            _ => panic!("wrong command"),
        }
        match parse_line("workspace 3").unwrap() {
            Command::Workspace { id } => assert_eq!(id, 3),
            _ => panic!("wrong command"),
        }
        match parse_line("spawn xterm").unwrap() {
            Command::Spawn { program } => assert_eq!(program, "xterm"),
            _ => panic!("wrong command"),
        }
        assert!(parse_line("bogus").is_err());
    }
}
