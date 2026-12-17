//! Host keys to what the guest expects: XT (set 1) scancodes for QEMU's
//! extended key events, and X11 keysyms as a fallback.
//!
//! Scancodes come from the *physical* key, so the guest applies its own
//! layout (ABNT2, US…) exactly as with a real keyboard.

use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, key::Physical};

/// XT scancode of a physical key; E0-prefixed keys have bit 7 set, as the
/// QEMU extended key event expects.
pub fn scancode(p: &Physical) -> Option<u32> {
    let Physical::Code(code) = p else { return None };
    use Code::*;
    Some(match code {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0a,
        Digit0 => 0x0b,
        Minus => 0x0c,
        Equal => 0x0d,
        Backspace => 0x0e,
        Tab => 0x0f,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1a,
        BracketRight => 0x1b,
        Enter => 0x1c,
        ControlLeft => 0x1d,
        KeyA => 0x1e,
        KeyS => 0x1f,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2a,
        Backslash => 0x2b,
        KeyZ => 0x2c,
        KeyX => 0x2d,
        KeyC => 0x2e,
        KeyV => 0x2f,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3a,
        F1 => 0x3b,
        F2 => 0x3c,
        F3 => 0x3d,
        F4 => 0x3e,
        F5 => 0x3f,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4a,
        Numpad4 => 0x4b,
        Numpad5 => 0x4c,
        Numpad6 => 0x4d,
        NumpadAdd => 0x4e,
        Numpad1 => 0x4f,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        // The extra key left of Z on ISO keyboards (\ | on ABNT2).
        IntlBackslash => 0x56,
        F11 => 0x57,
        F12 => 0x58,
        // ABNT2's / ? key, right of the period.
        IntlRo => 0x73,
        NumpadComma => 0x7e,
        NumpadEnter => 0x9c,
        ControlRight => 0x9d,
        NumpadDivide => 0xb5,
        PrintScreen => 0xb7,
        AltRight => 0xb8,
        Home => 0xc7,
        ArrowUp => 0xc8,
        PageUp => 0xc9,
        ArrowLeft => 0xcb,
        ArrowRight => 0xcd,
        End => 0xcf,
        ArrowDown => 0xd0,
        PageDown => 0xd1,
        Insert => 0xd2,
        Delete => 0xd3,
        SuperLeft => 0xdb,
        SuperRight => 0xdc,
        ContextMenu => 0xdd,
        _ => return None,
    })
}

/// X11 keysym for a logical key (fallback when scancodes are unavailable).
pub fn keysym(key: &Key) -> u32 {
    match key {
        Key::Character(s) => {
            let Some(c) = s.chars().next() else { return 0 };
            let cp = c as u32;
            // Latin-1 keysyms equal the code point; the rest use 0x01000000 + cp.
            if (0x20..=0x7e).contains(&cp) || (0xa0..=0xff).contains(&cp) { cp } else { 0x0100_0000 + cp }
        }
        Key::Named(n) => match n {
            Named::Enter => 0xff0d,
            Named::Tab => 0xff09,
            Named::Space => 0x20,
            Named::Backspace => 0xff08,
            Named::Escape => 0xff1b,
            Named::Delete => 0xffff,
            Named::Insert => 0xff63,
            Named::Home => 0xff50,
            Named::End => 0xff57,
            Named::PageUp => 0xff55,
            Named::PageDown => 0xff56,
            Named::ArrowLeft => 0xff51,
            Named::ArrowUp => 0xff52,
            Named::ArrowRight => 0xff53,
            Named::ArrowDown => 0xff54,
            Named::Shift => 0xffe1,
            Named::Control => 0xffe3,
            Named::Alt => 0xffe9,
            Named::AltGraph => 0xfe03,
            Named::Super => 0xffeb,
            Named::CapsLock => 0xffe5,
            Named::NumLock => 0xff7f,
            Named::ContextMenu => 0xff67,
            Named::PrintScreen => 0xff61,
            Named::F1 => 0xffbe,
            Named::F2 => 0xffbf,
            Named::F3 => 0xffc0,
            Named::F4 => 0xffc1,
            Named::F5 => 0xffc2,
            Named::F6 => 0xffc3,
            Named::F7 => 0xffc4,
            Named::F8 => 0xffc5,
            Named::F9 => 0xffc6,
            Named::F10 => 0xffc7,
            Named::F11 => 0xffc8,
            Named::F12 => 0xffc9,
            _ => 0,
        },
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keys() {
        assert_eq!(scancode(&Physical::Code(Code::KeyA)), Some(0x1e));
        assert_eq!(scancode(&Physical::Code(Code::ArrowUp)), Some(0xc8));
        assert_eq!(keysym(&Key::Character("a".into())), 0x61);
        assert_eq!(keysym(&Key::Character("ç".into())), 0xe7);
        assert_eq!(keysym(&Key::Named(Named::Enter)), 0xff0d);
    }
}
