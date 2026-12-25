//! Уведомления для spectedwm.
//!
//! Предоставляет IPC-команды для создания уведомлений.
//! Реальная интеграция с libnotify будет добавлена в follow-up.

use spectedwm_ipc::{self as ipc, Command, ExecOut};
use spectedwm_core::WmState;

/// Команда показывать уведомление.
/// Поля: summary — заголовок, body — текст, timeout — время жизни в мс.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Notify {
    pub summary: String,
    pub body: String,
    pub timeout: u32,
}

/// Выполнение команды уведомления.
pub fn execute_notification(cmd: &ipc::Command, state: &mut WmState) -> Result<ipc::ExecOut, ipc::IpcError> {
    match cmd {
        ipc::Command::Notify { summary, body, timeout } => {
            // TODO: интеграция с libnotify для отображения уведомления
            // Пока что командуAccepted, уведомление создастся при следующем запуске с libnotify
            let _ = (summary, body, timeout);
            Ok(ipc::ExecOut::Ok)
        }
        _ => Err(ipc::IpcError::Unknown("not a notification command".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notify_command() {
        use ipc::Command::Notify;
        let cmd = Notify {
            summary: "Test".into(),
            body: "simple".into(),
            timeout: 5000,
        };
        // Создаем команду через parse_line для проверки
        let parsed = ipc::parse_line("notify Test simple 5000");
        match parsed {
            Ok(ipc::Command::Notify { summary, body, timeout }) => {
                assert_eq!(summary, "Test");
                assert_eq!(body, "simple");
                assert_eq!(timeout, 5000);
            }
            Ok(_) => panic!("wrong command variant"),
            Err(e) => panic!("parse error: {e}"),
        }
    }
}
