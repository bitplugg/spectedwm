//! Статус-бар: периодически запрашивает статус у compositor'а
//! (через IPC-сокет) и печатает строку вида: `workspace 3 · 5 окон · 12:00:00`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

fn status_via_socket(socket: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.write_all(b"{\"cmd\":\"status\"}\n").ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if line.trim().is_empty() {
        return None;
    }
    Some(line.trim().to_string())
}

fn format_status(json: &serde_json::Value) -> String {
    // Ожидаемый формат: {"result":"status","data":{"current":3,"windows":5}}
    let data = json.get("data").cloned().unwrap_or(serde_json::Value::Null);
    let current = data.get("current").and_then(|v| v.as_i64()).unwrap_or(0);
    let windows = data.get("windows").and_then(|v| v.as_i64()).unwrap_or(0);
    let time = chrono_like_time();
    format!("workspace {current} · {windows} окон · {time}")
}

fn chrono_like_time() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}:{:02}", now / 3600 % 24, now / 60 % 60, now % 60)
}

fn main() {
    // Путь сокета задаётся через argv[1] или переменной.
    let socket = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("XDG_RUNTIME_DIR").ok().map(|d| format!("{d}/spectedwm.sock")))
        .unwrap_or_else(|| "/tmp/spectedwm.sock".into());
    loop {
        if let Some(line) = status_via_socket(&socket) {
            let json: serde_json::Value = serde_json::from_str(&line).unwrap_or(serde_json::Value::Null);
            if !json.is_null() {
                println!("{}", format_status(&json));
                continue;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
