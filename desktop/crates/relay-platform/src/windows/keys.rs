//! Windows virtual-key codes.

use crate::Key;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub fn named(key: Key) -> VIRTUAL_KEY {
    match key {
        Key::Enter => VK_RETURN,
        Key::Backspace => VK_BACK,
        Key::Tab => VK_TAB,
        Key::Escape => VK_ESCAPE,
        Key::Space => VK_SPACE,
        Key::Delete => VK_DELETE,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::F(n) => VIRTUAL_KEY(VK_F1.0 + u16::from(n.clamp(1, 12)) - 1),
    }
}

/// Whether the key needs the "extended" flag in `SendInput`.
pub fn is_extended(vk: VIRTUAL_KEY) -> bool {
    matches!(
        vk,
        VK_LEFT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_DELETE
            | VK_LWIN
    )
}

/// Virtual key for a character in the current layout (for shortcuts).
pub fn for_char(c: char) -> Option<VIRTUAL_KEY> {
    let mut buf = [0u16; 2];
    let unit = c.encode_utf16(&mut buf);
    if unit.len() != 1 {
        return None;
    }
    let r = unsafe { VkKeyScanW(unit[0]) };
    if r == -1 {
        return None;
    }
    Some(VIRTUAL_KEY((r as u16) & 0xff))
}
