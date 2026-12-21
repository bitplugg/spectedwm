//! Лаунчер приложений: ищет .desktop-файлы и запускает по совпадению.

use std::path::PathBuf;

fn desktop_dirs() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from(format!("{}/.local/share/applications", std::env::var("HOME").unwrap_or_default())),
    ]
}

fn main() {
    // Если передан паттерн — ищем приложения по нему.
    let pattern = std::env::args().nth(1).unwrap_or_default();
    if pattern.is_empty() {
        println!("usage: spectedwm-launcher [pattern]");
        return;
    }
    let mut apps = Vec::new();
    for dir in desktop_dirs() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("desktop") {
                    let content = std::fs::read_to_string(&p).unwrap_or_default();
                    if content.contains("Name=") || content.contains("Exec=") {
                        apps.push((p, content));
                    }
                }
            }
        }
    }
    for (p, content) in apps {
        let name = content
            .lines()
            .find(|l| l.starts_with("Name="))
            .and_then(|l| l[5..].trim().strip_prefix('=').map(|s| s.to_string()))
            .unwrap_or_default();
        if name.to_lowercase().contains(&pattern.to_lowercase()) {
            println!("{}: {}", name, p.display());
        }
    }
}
