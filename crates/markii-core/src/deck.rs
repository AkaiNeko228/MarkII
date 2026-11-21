//! Stream deck: buttons the paired Android app can press on this PC.
//!
//! The buttons live in `<config>/deck.json`, written with Mark II's defaults the
//! first time it is read. To press, the app only ever sends a button **id**: what
//! each button does (keys, programs, links) is decided here, on the PC.
//! It only works while "Permitir botões (stream deck)" is on in Settings.
//!
//! Editing from the app (add / change / remove buttons and what they do) is a
//! third switch, "Permitir editar os botões pelo app", off by default. Without it
//! the app can neither read nor change the actions; with it, every change goes
//! through [`validate`] before it is written.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// play_pause | next | prev | stop | vol_up | vol_down | mute
    Media { key: String },
    /// A key combination, e.g. "ctrl+shift+esc", "win+shift+s", "alt+tab", "f5".
    Keys { keys: String },
    /// Opens a program, file, folder or http(s) link (as a double click would).
    Open {
        target: String,
        #[serde(default)]
        args: String,
    },
    /// Types a text into the window in focus (any language, emojis included).
    Text { text: String },
    /// Locks Windows (Win+L).
    Lock,
    /// Re-applies the RGB colors saved in Mark II.
    RgbSaved,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Button {
    pub id: String,
    pub label: String,
    /// Icon name the app draws: play, next, prev, stop, vol_up, vol_down, mute, shot,
    /// tasks, desktop, lock, calc, folder, rgb, link, app, keys, mic, game, music, chat.
    #[serde(default)]
    pub icon: String,
    /// "#rrggbb"; empty = the app's theme color.
    #[serde(default)]
    pub color: String,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    /// Columns on a landscape screen (the app uses fewer when it stands up).
    pub columns: u32,
    pub buttons: Vec<Button>,
}

fn b(id: &str, label: &str, icon: &str, color: &str, action: Action) -> Button {
    Button { id: id.into(), label: label.into(), icon: icon.into(), color: color.into(), action }
}
fn media(k: &str) -> Action {
    Action::Media { key: k.into() }
}
fn keys(k: &str) -> Action {
    Action::Keys { keys: k.into() }
}

impl Default for Deck {
    fn default() -> Self {
        Deck {
            columns: 5,
            buttons: vec![
                b("prev", "Anterior", "prev", "#5b8def", media("prev")),
                b("play", "Play / Pause", "play", "#3ecf8e", media("play_pause")),
                b("next", "Próxima", "next", "#5b8def", media("next")),
                b("vol_down", "Volume −", "vol_down", "#8e7cf0", media("vol_down")),
                b("vol_up", "Volume +", "vol_up", "#8e7cf0", media("vol_up")),
                b("mute", "Mudo", "mute", "#f05b7a", media("mute")),
                b("shot", "Captura de tela", "shot", "#f0b35b", keys("win+shift+s")),
                b("tasks", "Gerenciador de tarefas", "tasks", "#f0b35b", keys("ctrl+shift+esc")),
                b("desktop", "Área de trabalho", "desktop", "#4fc3d9", keys("win+d")),
                b("explorer", "Explorador", "folder", "#4fc3d9", keys("win+e")),
                b("calc", "Calculadora", "calc", "#9aa4b2", Action::Open { target: "calc.exe".into(), args: String::new() }),
                b("rgb", "RGB salvo", "rgb", "#e86bf0", Action::RgbSaved),
                b("game_bar", "Xbox Game Bar", "game", "#3ecf8e", keys("win+g")),
                b("emoji", "Emojis", "chat", "#f0b35b", keys("win+.")),
                b("lock", "Bloquear PC", "lock", "#f05b7a", Action::Lock),
            ],
        }
    }
}

pub fn path() -> PathBuf {
    crate::log::dir().join("deck.json")
}

/// Reads deck.json (creating it with the defaults when missing). A broken file
/// is reported in the log and gives an empty deck, never the defaults over it.
pub fn load() -> Deck {
    let p = path();
    match std::fs::read_to_string(&p) {
        Ok(s) => match serde_json::from_str::<Deck>(&s) {
            Ok(mut d) => {
                d.buttons.truncate(MAX_BUTTONS);
                match validate(d) {
                    Ok(d) => d,
                    Err(e) => {
                        crate::log::error(format!("deck: deck.json com erro ({e}); corrija o arquivo"));
                        Deck { columns: 5, buttons: Vec::new() }
                    }
                }
            }
            Err(e) => {
                crate::log::error(format!("deck: deck.json inválido ({e}); corrija o arquivo"));
                Deck { columns: 5, buttons: Vec::new() }
            }
        },
        Err(_) => {
            let d = Deck::default();
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&p, serde_json::to_string_pretty(&d).unwrap_or_default());
            d
        }
    }
}

/// Opens deck.json in the default text editor (creates it first if needed).
pub fn edit() {
    let _ = load();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("notepad.exe").arg(path()).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path()).spawn();
    }
}

pub const MEDIA_KEYS: [&str; 7] = ["play_pause", "next", "prev", "stop", "vol_up", "vol_down", "mute"];
pub const MAX_BUTTONS: usize = 40;

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(max).collect::<String>().trim().to_string()
}

/// Checks a deck (from deck.json or from the app) and tidies it: trims texts,
/// clamps columns, refuses unknown keys, duplicate ids, bad colors and empty programs.
pub fn validate(mut d: Deck) -> Result<Deck, String> {
    d.columns = d.columns.clamp(1, 8);
    if d.buttons.len() > MAX_BUTTONS {
        return Err(format!("no máximo {MAX_BUTTONS} botões"));
    }
    let mut seen = std::collections::HashSet::new();
    for b in &mut d.buttons {
        b.id = b.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(40).collect();
        b.label = clean(&b.label, 60).replace(['\n', '\t'], " ");
        b.icon = clean(&b.icon, 20);
        b.color = clean(&b.color, 7);
        let name = if b.label.is_empty() { b.id.clone() } else { b.label.clone() };
        if b.id.is_empty() {
            return Err(format!("o botão \"{name}\" está sem id"));
        }
        if !seen.insert(b.id.clone()) {
            return Err(format!("dois botões com o id \"{}\"", b.id));
        }
        if !b.color.is_empty() && !(b.color.len() == 7 && b.color.starts_with('#') && b.color[1..].chars().all(|c| c.is_ascii_hexdigit())) {
            return Err(format!("\"{name}\": cor inválida ({}), use #rrggbb", b.color));
        }
        match &mut b.action {
            Action::Media { key } => {
                if !MEDIA_KEYS.contains(&key.as_str()) {
                    return Err(format!("\"{name}\": tecla de mídia desconhecida ({key})"));
                }
            }
            Action::Keys { keys } => {
                *keys = clean(keys, 60);
                parse_keys(keys).map_err(|e| format!("\"{name}\": {e}"))?;
            }
            Action::Open { target, args } => {
                *target = clean(target, 400);
                *args = clean(args, 400);
                if target.is_empty() {
                    return Err(format!("\"{name}\": falta o programa, pasta ou link"));
                }
            }
            Action::Text { text } => {
                *text = text.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(500).collect();
                if text.is_empty() {
                    return Err(format!("\"{name}\": falta o texto"));
                }
            }
            Action::Lock | Action::RgbSaved => {}
        }
    }
    Ok(d)
}

/// Writes deck.json after [`validate`]; returns the deck as saved.
pub fn save(d: Deck) -> Result<Deck, String> {
    let d = validate(d)?;
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(&d).map_err(|e| e.to_string())?;
    // write next to it and swap, so a crash never leaves half a file
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    Ok(d)
}

/// What the app receives: never the action itself, only how to draw the button.
pub fn public_json(d: &Deck) -> serde_json::Value {
    let list: Vec<_> = d
        .buttons
        .iter()
        .map(|b| {
            let kind = match &b.action {
                Action::Media { .. } => "media",
                Action::Keys { .. } => "keys",
                Action::Open { .. } => "open",
                Action::Text { .. } => "text",
                Action::Lock => "lock",
                Action::RgbSaved => "rgb",
            };
            serde_json::json!({"id": b.id, "label": b.label, "icon": b.icon, "color": b.color, "kind": kind})
        })
        .collect();
    serde_json::json!({"columns": d.columns, "buttons": list})
}

/// Runs a button's action (in the background; RGB can take a few seconds).
pub fn run(a: Action) {
    std::thread::spawn(move || {
        if let Err(e) = run_now(&a) {
            crate::log::warn(format!("deck: {e}"));
        }
    });
}

fn run_now(a: &Action) -> Result<(), String> {
    match a {
        Action::Media { key } => {
            let vk = match key.as_str() {
                "play_pause" => 0xB3,
                "next" => 0xB0,
                "prev" => 0xB1,
                "stop" => 0xB2,
                "vol_up" => 0xAF,
                "vol_down" => 0xAE,
                "mute" => 0xAD,
                other => return Err(format!("tecla de mídia desconhecida: {other}")),
            };
            send_keys(&[vk])
        }
        Action::Keys { keys } => send_keys(&parse_keys(keys)?),
        Action::Open { target, args } => open(target, args),
        Action::Text { text } => type_text(text),
        Action::Lock => lock(),
        Action::RgbSaved => crate::rgb::apply_saved().map(|_| ()),
    }
}

/// "ctrl+shift+esc" -> virtual-key codes, modifiers first.
pub fn parse_keys(s: &str) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        let vk: u16 = match part.as_str() {
            "ctrl" | "control" => 0x11,
            "shift" => 0x10,
            "alt" => 0x12,
            "win" | "super" | "meta" => 0x5B,
            "esc" | "escape" => 0x1B,
            "tab" => 0x09,
            "enter" | "return" => 0x0D,
            "space" | "espaço" => 0x20,
            "backspace" => 0x08,
            "delete" | "del" => 0x2E,
            "insert" | "ins" => 0x2D,
            "home" => 0x24,
            "end" => 0x23,
            "pgup" | "pageup" => 0x21,
            "pgdn" | "pagedown" => 0x22,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "printscreen" | "prtsc" => 0x2C,
            "." | "period" => 0xBE,
            "," | "comma" => 0xBC,
            "-" | "minus" => 0xBD,
            "=" | "plus" => 0xBB,
            // numeric keypad ("+" separates keys, so it has names here)
            p if p.len() == 4 && p.starts_with("num") && p.as_bytes()[3].is_ascii_digit() => 0x60 + (p.as_bytes()[3] - b'0') as u16,
            "num*" | "nummul" | "multiply" => 0x6A,
            "numplus" | "numadd" | "add" => 0x6B,
            "num-" | "numminus" | "numsub" | "subtract" => 0x6D,
            "num." | "numdot" | "decimal" => 0x6E,
            "num/" | "numdiv" | "divide" => 0x6F,
            "numlock" => 0x90,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => p.to_ascii_uppercase().as_bytes()[0] as u16,
            p if p.starts_with('f') && p[1..].parse::<u16>().is_ok_and(|n| (1..=24).contains(&n)) => 0x6F + p[1..].parse::<u16>().unwrap(),
            "" => return Err(format!("atalho vazio em \"{s}\"")),
            other => return Err(format!("tecla desconhecida \"{other}\" em \"{s}\"")),
        };
        out.push(vk);
    }
    if out.is_empty() || out.len() > 5 {
        return Err(format!("atalho inválido: \"{s}\""));
    }
    Ok(out)
}

#[cfg(windows)]
fn send_keys(vks: &[u16]) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP};
    let extended = |vk: u16| matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x6F | 0x90 | 0xAD..=0xB3);
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: (if up { KEYEVENTF_KEYUP } else { 0 }) | (if extended(vk) { KEYEVENTF_EXTENDEDKEY } else { 0 }),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut inputs: Vec<INPUT> = vks.iter().map(|&v| key(v, false)).collect();
    inputs.extend(vks.iter().rev().map(|&v| key(v, true)));
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("o Windows bloqueou as teclas (uma janela de administrador está em foco?)".into())
    }
}

#[cfg(windows)]
fn open(target: &str, args: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let target = target.trim();
    if target.is_empty() {
        return Err("botão \"abrir\" sem programa".into());
    }
    let lower = target.to_ascii_lowercase();
    if lower.contains("://") && !(lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("steam://")) {
        return Err(format!("link não permitido: {target}"));
    }
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (verb, t, a) = (w("open"), w(target), w(args));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), t.as_ptr(), if args.is_empty() { std::ptr::null() } else { a.as_ptr() }, std::ptr::null(), SW_SHOWNORMAL) };
    if r as isize > 32 {
        Ok(())
    } else {
        Err(format!("não consegui abrir {target} (erro {})", r as isize))
    }
}

/// Types text as Unicode key events (layout independent); "\n" becomes Enter.
#[cfg(windows)]
fn type_text(text: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE};
    let ev = |vk: u16, scan: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let mut inputs = Vec::new();
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        if unit == '\n' as u16 {
            inputs.push(ev(0x0D, 0, 0));
            inputs.push(ev(0x0D, 0, KEYEVENTF_KEYUP));
        } else {
            inputs.push(ev(0, unit, KEYEVENTF_UNICODE));
            inputs.push(ev(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
    }
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("o Windows bloqueou o texto (uma janela de administrador está em foco?)".into())
    }
}

#[cfg(not(windows))]
fn type_text(_text: &str) -> Result<(), String> {
    Err("digitar texto só no Windows por enquanto".into())
}

#[cfg(windows)]
fn lock() -> Result<(), String> {
    let ok = unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() };
    if ok != 0 {
        Ok(())
    } else {
        Err("não consegui bloquear o Windows".into())
    }
}

#[cfg(not(windows))]
fn send_keys(_vks: &[u16]) -> Result<(), String> {
    Err("teclas do stream deck só no Windows por enquanto".into())
}

#[cfg(not(windows))]
fn open(target: &str, args: &str) -> Result<(), String> {
    let mut c = std::process::Command::new("xdg-open");
    c.arg(target);
    if !args.is_empty() {
        return Err("argumentos só no Windows".into());
    }
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn lock() -> Result<(), String> {
    std::process::Command::new("loginctl").arg("lock-session").spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse() {
        assert_eq!(parse_keys("ctrl+shift+esc").unwrap(), vec![0x11, 0x10, 0x1B]);
        assert_eq!(parse_keys("Win + D").unwrap(), vec![0x5B, 0x44]);
        assert_eq!(parse_keys("f5").unwrap(), vec![0x74]);
        assert_eq!(parse_keys("win+.").unwrap(), vec![0x5B, 0xBE]);
        assert_eq!(parse_keys("num-").unwrap(), vec![0x6D]);
        assert_eq!(parse_keys("ctrl+numplus").unwrap(), vec![0x11, 0x6B]);
        assert_eq!(parse_keys("num7+num/").unwrap(), vec![0x67, 0x6F]);
        assert_eq!(parse_keys("-").unwrap(), vec![0xBD], "main-keyboard minus stays the same");
        assert!(parse_keys("ctrl+banana").is_err());
        assert!(parse_keys("").is_err());
    }

    #[test]
    fn defaults_round_trip_and_hide_actions() {
        let d = Deck::default();
        let s = serde_json::to_string(&d).unwrap();
        let back: Deck = serde_json::from_str(&s).unwrap();
        assert_eq!(back.buttons.len(), d.buttons.len());
        for b in &d.buttons {
            if let Action::Keys { keys } = &b.action {
                parse_keys(keys).unwrap();
            }
        }
        let public = public_json(&d).to_string();
        assert!(!public.contains("calc.exe") && !public.contains("ctrl+shift+esc"), "{public}");
        assert!(validate(d).is_ok());
    }

    #[test]
    fn validate_refuses_bad_buttons() {
        let one = |a: Action| Deck { columns: 99, buttons: vec![b("x", " Oi\n", "", "", a)] };
        let ok = validate(one(Action::Text { text: "olá 👋".into() })).unwrap();
        assert_eq!((ok.columns, ok.buttons[0].label.as_str()), (8, "Oi"));
        assert!(validate(one(keys("ctrl+banana"))).is_err());
        assert!(validate(one(media("louder"))).is_err());
        assert!(validate(one(Action::Open { target: "  ".into(), args: String::new() })).is_err());
        assert!(validate(one(Action::Text { text: String::new() })).is_err());
        let mut bad_color = one(Action::Lock);
        bad_color.buttons[0].color = "red".into();
        assert!(validate(bad_color).is_err());
        let mut dup = one(Action::Lock);
        dup.buttons.push(dup.buttons[0].clone());
        assert!(validate(dup).is_err());
        let json = r#"{"columns":4,"buttons":[{"id":"t","label":"Oi","action":{"type":"text","text":"bom dia"}}]}"#;
        let d: Deck = serde_json::from_str(json).unwrap();
        assert_eq!(d.buttons[0].action, Action::Text { text: "bom dia".into() });
    }
}
