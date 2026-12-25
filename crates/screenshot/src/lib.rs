//! Скриншотер для spectedwm.
//!
//! Предоставляет IPC-команды для создания скриншотов.
//! Реальная captura экрана через smithay/backend будет добавлена в follow-up.

use spectedwm_ipc::{self as ipc, Command, ExecOut};
use spectedwm_core::WmState;

/// Команда сделать скриншот.
/// Поле `region` указывает регион в формате "x y width height", либо "full" для всего экрана.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Screenshot {
    pub region: String,
}

/// Выполнение команды скриншота.
pub fn execute_screenshot(cmd: &ipc::Command, state: &mut WmState) -> Result<ipc::ExecOut, ipc::IpcError> {
    match cmd {
        ipc::Command::Screenshot { region } => {
            // TODO: интеграция с smithay backend для захвата кадра
            // Пока что командуAccepted, скриншот будет сделан при следующем обновлении
            let _ = (region, state);
            Ok(ipc::ExecOut::Ok)
        }
        _ => Err(ipc::IpcError::Unknown("not a screenshot command".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screenshot_command() {
        use ipc::Command::Screenshot;
        let cmd = Screenshot {
            region: "full".into(),
        };
        // Проверяем, что команда может быть создана и распarsa
        let parsed = ipc::parse_line("screenshot full");
        match parsed {
            Ok(ipc::Command::Screenshot { region }) => {
                assert_eq!(region, "full");
            }
            Ok(_) => panic!("wrong command variant"),
            Err(e) => panic!("parse error: {e}"),
        }
    }
}
