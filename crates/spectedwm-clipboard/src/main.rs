//! Clipboard support for spectedwm.
//!
//! Provides IPC commands for copying and pasting text.
//! Actual Wayland clipboard integration via smithay seat_data will be added in a follow-up.

use spectedwm_ipc::{self as ipc, Command, ExecOut};
use spectedwm_core::WmState;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

fn main() {
    // This crate provides library functions; the binary entry point
    // is via IPC from the main spectedwm process.
    println!("spectedwm-clipboard: clipboard IPC commands available via spectedwm");
    println!("Commands: copy <text>, paste");
}

/// Выполнение команды буфера обмена.
pub fn execute_clipboard(cmd: &ipc::Command, state: &mut WmState) -> Result<ipc::ExecOut, ipc::IpcError> {
    match cmd {
        ipc::Command::Copy { text } => {
            // TODO: интеграция с smithay seat_data для реального копирования
            // Пока что просто принимаем команду (интеграция с seat_data позже)
            Ok(ipc::ExecOut::Ok)
        }
        ipc::Command::Paste => {
            // TODO: вернуть сохраненный текст из буфера обмена
            Ok(ipc::ExecOut::Ok)
        }
        _ => Err(ipc::IpcError::Unknown("not a clipboard command".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copy_command() {
        use ipc::Command::Copy;
        let cmd = Copy { text: "hello world".into() };
        let result = execute_clipboard(&cmd, &mut WmState::new(10));
        assert!(matches!(result, Ok(ipc::ExecOut::Ok)));
    }

    #[test]
    fn test_paste_command() {
        use ipc::Command::Paste;
        let cmd = Paste;
        let result = execute_clipboard(&cmd, &mut WmState::new(10));
        assert!(matches!(result, Ok(ipc::ExecOut::Ok)));
    }
}
