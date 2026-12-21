//! Конвертер конфигов i3/sway → spectedwm (Lua).
//! Пример: spectedwm-porter config.i3 -o config.lua

use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: spectedwm-porter <input> [-o output]");
        std::process::exit(1);
    }
    let input = &args[1];
    let output = args
        .iter()
        .position(|a| a == "-o")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "config.lua".into());
    let src = match fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ошибка чтения {input}: {e}");
            std::process::exit(1);
        }
    };
    let out = convert(&src);
    match fs::write(&output, out) {
        Ok(()) => println!("записан {output}"),
        Err(e) => {
            eprintln!("ошибка записи: {e}");
            std::process::exit(1);
        }
    }
}

fn convert(src: &str) -> String {
    let mut mod_key = "Super".to_string();
    let mut bindings: Vec<(String, String)> = Vec::new();
    let mut autostart: Vec<String> = Vec::new();

    for line in src.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("set $mod ") {
            mod_key = match rest.trim() {
                "Mod1" => "Alt".into(),
                "Mod4" => "Super".into(),
                _ => "Super".into(),
            };
        } else if let Some(rest) = line.strip_prefix("bindsym ") {
            let tokens: Vec<&str> = rest.split_whitespace().collect();
            if tokens.is_empty() || !tokens[0].starts_with("$mod") {
                continue;
            }
            let key = tokens[0].replace("$mod", &mod_key);
            match tokens.get(1).copied() {
                Some("exec") => {
                    if let Some(program) = tokens.get(2) {
                        bindings.push((key, format!("spawn {program}")));
                    }
                }
                Some("workspace") => {
                    if let Some(id) = tokens.last() {
                        bindings.push((key, format!("workspace {id}")));
                    }
                }
                _ => {}
            }
        } else if line.starts_with("exec_always ") || line.starts_with("exec --no-startup ") {
            let cmd = line.split_whitespace().nth(1).unwrap_or("");
            if !cmd.is_empty() {
                autostart.push(cmd.to_string());
            }
        } else if line.starts_with("exec ") {
            let cmd = line.split_whitespace().nth(1).unwrap_or("");
            if !cmd.is_empty() {
                autostart.push(cmd.to_string());
            }
        }
    }

    let mut out = String::new();
    out.push_str("-- Конвертированный конфиг spectedwm (сгенерирован spectedwm-porter)\n");
    out.push_str("spectedwm = {\n");
    out.push_str(&format!("  mod = \"{}\",\n", mod_key));
    out.push_str("  workspaces = 10,\n");
    out.push_str("  keybindings = {\n");
    for (k, v) in &bindings {
        out.push_str(&format!("    [\"{}\"] = \"{}\",\n", k, v));
    }
    out.push_str("  },\n");
    out.push_str("  autostart = {\n");
    for a in &autostart {
        out.push_str(&format!("    \"{}\",\n", a));
    }
    out.push_str("  },\n");
    out.push_str("  bar = { enabled = true, position = \"top\" },\n");
    out.push_str("  decorations = { borders = true, rounded_corners = true, shadows = true, floating_titles = false },\n");
    out.push_str("  animations = true,\n");
    out.push_str("  theme = \"dark\",\n");
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_basic() {
        let src = "set $mod Mod4\nbindsym $mod+Return exec alacritty\nbindsym $mod+1 workspace number 1\n";
        let out = convert(src);
        assert!(out.contains("mod = \"Super\""));
        assert!(out.contains("[\"Super+Return\"] = \"spawn alacritty\""));
        assert!(out.contains("[\"Super+1\"] = \"workspace 1\""));
    }
}
