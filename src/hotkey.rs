//! Global hotkey parsing and registration helpers.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: HOT_KEY_MODIFIERS,
    pub vk: u32,
}

pub fn parse(spec: &str) -> Option<Hotkey> {
    let mut modifiers = MOD_NOREPEAT;
    let mut have_modifier = false;
    let mut vk: Option<u32> = None;
    for raw in spec.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let part = raw.to_ascii_lowercase();
        match part.as_str() {
            "ctrl" | "control" => {
                modifiers |= MOD_CONTROL;
                have_modifier = true;
            }
            "alt" => {
                modifiers |= MOD_ALT;
                have_modifier = true;
            }
            "shift" => {
                modifiers |= MOD_SHIFT;
                have_modifier = true;
            }
            "win" | "super" | "meta" => {
                modifiers |= MOD_WIN;
                have_modifier = true;
            }
            _ => {
                if vk.is_some() {
                    return None;
                }
                vk = key_code(&part);
            }
        }
    }
    let vk = vk?;
    if !have_modifier {
        // A bare key would steal normal typing; refuse to register it.
        return None;
    }
    Some(Hotkey { modifiers, vk })
}

fn key_code(part: &str) -> Option<u32> {
    match part {
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "escape" | "esc" => Some(0x1B),
        "enter" | "return" => Some(0x0D),
        "insert" | "ins" => Some(0x2D),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "pause" => Some(0x13),
        "printscreen" | "prtsc" => Some(0x2C),
        _ => {
            if part.len() == 1 {
                let c = part.chars().next()?.to_ascii_uppercase();
                if c.is_ascii_alphabetic() {
                    return Some(c as u32);
                }
                if c.is_ascii_digit() {
                    return Some(c as u32);
                }
                return None;
            }
            if let Some(rest) = part.strip_prefix('f') {
                if let Ok(n) = rest.parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(0x6F + n);
                    }
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults() {
        let hk = parse("Ctrl+Alt+L").unwrap();
        assert_eq!(hk.vk, 'L' as u32);
        assert!(hk.modifiers.contains(MOD_CONTROL));
        assert!(hk.modifiers.contains(MOD_ALT));
        assert!(hk.modifiers.contains(MOD_NOREPEAT));
    }

    #[test]
    fn parses_function_keys_and_shift() {
        let hk = parse("Shift+F12").unwrap();
        assert_eq!(hk.vk, 0x7B);
        assert!(hk.modifiers.contains(MOD_SHIFT));
    }

    #[test]
    fn rejects_bare_keys_and_garbage() {
        assert!(parse("L").is_none());
        assert!(parse("Ctrl+").is_none());
        assert!(parse("Ctrl+Alt+L+M").is_none());
        assert!(parse("Ctrl+Alt+??").is_none());
    }

    #[test]
    fn case_insensitive() {
        assert!(parse("ctrl+alt+h").is_some());
        assert!(parse("CONTROL+SHIFT+A").is_some());
    }
}
