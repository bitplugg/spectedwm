//! Точка входа spectedwm: загрузка конфига, IPC-сервер, REPL, автозапуск.

mod backend;

use spectedwm_core::workspace::WmState;
use spectedwm_config::Config;
use spectedwm_ipc::{self as ipc, Command, ExecOut};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::path::Path;

fn default_socket() -> String {
    std::env::var("XDG_RUNTIME_DIR")
        .map(|d| format!("{d}/{}sock", env!("CARGO_PKG_NAME")))
        .unwrap_or_else(|_| format!("/{}sock", env!("CARGO_PKG_NAME")))
}

fn default_config_path() -> String {
    if let Ok(d) = std::env::var("XDG_CONFIG_HOME") {
        let name = env!("CARGO_PKG_NAME");
        return format!("{d}/{name}/config.lua");
    }
    "config/default.lua".into()
}

fn status_data(state: &WmState) -> serde_json::Value {
    let ws = state.current();
    let (current, windows) = match ws {
        Some(w) => (w.index, w.tree.windows().len() + w.floating.len()),
        None => (0, 0),
    };
    serde_json::json!({ "current": current, "windows": windows })
}

fn send_json(stream: &mut UnixStream, value: &serde_json::Value) {
    if let Ok(s) = serde_json::to_string(value) {
        let _ = stream.write_all(s.as_bytes());
        let _ = stream.write_all(b"\n");
    }
}

fn send_error(stream: &mut UnixStream, msg: &str) {
    let v = serde_json::json!({ "error": msg });
    send_json(stream, &v);
}

fn ipc_server(socket: &str, state: Arc<Mutex<WmState>>) {
    // Убираем старый сокет, если он остался от предыдущего запуска.
    let _ = std::fs::remove_file(socket);
    let listener = match UnixListener::bind(socket) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("не удалось привязать IPC-сокет {socket}: {e}");
            return;
        }
    };
    eprintln!("IPC-сокет: {socket}");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let Ok(reader_clone) = stream.try_clone() else { continue };
        let mut reader = BufReader::new(reader_clone);
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            continue;
        }
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        let cmd: Command = match serde_json::from_str(&line) {
            Ok(c) => c,
            Err(e) => {
                send_error(&mut stream, &format!("bad json: {e}"));
                continue;
            }
        };
        let result = match &cmd {
            Command::Status => {
                let s = state.lock().unwrap();
                ExecOut::Status(status_data(&s))
            }
            _ => {
                let mut s = state.lock().unwrap();
                match ipc::execute(&cmd, &mut s) {
                    Ok(r) => r,
                    Err(e) => {
                        send_error(&mut stream, &e.to_string());
                        continue;
                    }
                }
            }
        };
        let resp = serde_json::to_value(&result)
            .unwrap_or(serde_json::json!({ "result": "error" }));
        if stream.write_all(resp.to_string().as_bytes()).is_err() {
            continue;
        }
        let _ = stream.write_all(b"\n");
        if matches!(result, ExecOut::Quit) {
            std::process::exit(0);
        }
    }
}

fn repl_loop(state: Arc<Mutex<WmState>>) {
    for line in std::io::stdin().lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        match ipc::parse_line(&line) {
            Ok(cmd) => {
                let mut s = state.lock().unwrap();
                match ipc::execute(&cmd, &mut s) {
                    Ok(ExecOut::Ok) => println!("ok: {line}"),
                    Ok(ExecOut::Quit) => std::process::exit(0),
                    Ok(ExecOut::Status(_)) => {}
                    Err(e) => eprintln!("error: {e}"),
                }
            }
            Err(e) => eprintln!("parse error: {e}"),
        }
    }
}

fn watch_config(path: &Path, state: Arc<Mutex<WmState>>) {
    let mut last = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let Ok(meta) = std::fs::metadata(path) else { continue };
        let Ok(modified) = meta.modified() else { continue };
        if last.map(|l| modified > l).unwrap_or(true) {
            if let Ok(c) = Config::load(path) {
                if let Ok(mut s) = state.lock() {
                    s.resize_workspaces(c.workspaces);
                }
                println!("config reloaded (workspaces: {})", c.workspaces);
            }
            last = Some(modified);
        }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut config_path: Option<String> = None;
    let mut check = false;
    let mut version = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--config" => {
                i += 1;
                if args.get(i).is_some() {
                    config_path = args.get(i).cloned();
                }
            }
            "--check-config" => check = true,
            "--version" => version = true,
            _ => {}
        }
        i += 1;
    }

    if version {
        println!("spectedwm 0.1.0");
        return std::process::ExitCode::SUCCESS;
    }

    if check {
        match config_path {
            Some(p) => match Config::load(&p) {
                Ok(_) => {
                    println!("config OK: {p}");
                    return std::process::ExitCode::SUCCESS;
                }
                Err(e) => {
                    eprintln!("config error: {e}");
                    return std::process::ExitCode::FAILURE;
                }
            },
            None => match Config::load_str(&std::fs::read_to_string("config/default.lua").unwrap_or_default()) {
                Ok(_) => println!("config OK: default"),
                Err(e) => {
                    eprintln!("config error: {e}");
                    return std::process::ExitCode::FAILURE;
                }
            },
        }
    }

    let path = config_path.unwrap_or_else(default_config_path);
    let config = match Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("config error: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let socket = if config.ipc_socket.is_empty() {
        default_socket()
    } else {
        config.ipc_socket.clone()
    };

    let state = Arc::new(Mutex::new(WmState::new(config.workspaces)));

    for prog in &config.autostart {
        if let Ok(mut s) = state.lock() {
            s.spawn(prog);
        }
    }

    let cfg_path = path.clone();
    let watch_state = state.clone();
    std::thread::spawn(move || watch_config(Path::new(&cfg_path), watch_state));

    let srv_state = state.clone();
    std::thread::spawn(move || ipc_server(&socket, srv_state));

    if config.enable_repl {
        let repl_state = state.clone();
        std::thread::spawn(move || repl_loop(repl_state));
    }

    backend::run(&config);

    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    #[test]
    fn ipc_server_answers_status() {
        let dir = std::env::temp_dir().join("spects-ipc-test");
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("test.sock");
        let _ = std::fs::remove_file(&socket);
        let state = Arc::new(Mutex::new(WmState::new(10)));
        let srv = state.clone();
        let sock = socket.to_string_lossy().into_owned();
        std::thread::spawn(move || ipc_server(&sock, srv));
        std::thread::sleep(Duration::from_millis(300));
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.write_all(b"{\"cmd\":\"status\"}\n").unwrap();
        let mut reader = BufReader::new(stream);
        let mut buf = String::new();
        reader.read_line(&mut buf).unwrap();
        assert!(buf.contains("\"result\":\"Status\""), "buf={buf}");
        assert!(buf.contains("\"current\""), "buf={buf}");
    }
}
