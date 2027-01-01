//! Hears the hotkeys in games that switch off the usual ones of Windows, like League of Legends. Only while a game is in
//! front. Every other key is forgotten right away, and nothing is written down.

use crate::config::Hotkey;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::{GetMessageTime, RI_KEY_BREAK};

/// The keys that go with others, with their bits of `Hotkey::modifiers`.
const MODIFIERS: [(u16, u32); 3] = [(VK_MENU.0, 1), (VK_CONTROL.0, 2), (VK_SHIFT.0, 4)];

#[derive(Default)]
struct Keys {
    /// The command of each hotkey, its modifiers and its key.
    wanted: Vec<(usize, u32, u32)>,
    held: u32,
    /// The hotkey's own key while it is down. Windows repeats a key that stays down.
    down: Option<u16>,
}

impl Keys {
    /// The command of a hotkey that was pressed just now.
    fn next(&mut self, key: u16, up: bool) -> Option<usize> {
        if let Some((_, bit)) = MODIFIERS.iter().find(|m| m.0 == key) {
            self.held = if up { self.held & !bit } else { self.held | bit };
            return None;
        }
        if up {
            self.down.take_if(|d| *d == key);
            return None;
        }
        if self.down == Some(key) {
            return None;
        }
        let with = |held: u32| self.wanted.iter().find(|w| w.2 == key as u32 && w.1 == held).map(|w| w.0);
        // The same as in `hold_hotkeys`: Ctrl and Shift may be held too, but another hotkey with them goes first.
        let more = || self.wanted.iter().find(|w| w.2 == key as u32 && crate::more_held(w.1).any(|m| w.1 | m == self.held)).map(|w| w.0);
        let found = with(self.held).or_else(more);
        if found.is_some() {
            self.down = Some(key);
        }
        found
    }
}

/// Lets one press do its work once, also when both ways hear it.
#[derive(Default)]
struct Once {
    last: Option<(usize, bool, i32)>,
}

impl Once {
    /// `time` is in milliseconds.
    fn is_new(&mut self, id: usize, direct: bool, time: i32) -> bool {
        if self.last.is_some_and(|(i, d, t)| i == id && d != direct && time.wrapping_sub(t).abs() < 200) {
            return false;
        }
        self.last = Some((id, direct, time));
        true
    }
}

thread_local! {
    static KEYS: RefCell<Keys> = RefCell::default();
    static ONCE: RefCell<Once> = RefCell::default();
}

/// Starts to listen for these hotkeys, or stops without any.
pub fn listen(window: HWND, hotkeys: &[(usize, &Hotkey)]) {
    let on = !hotkeys.is_empty();
    let is_down = |key: u32| unsafe { GetAsyncKeyState(key as i32) } < 0;
    let held = MODIFIERS.iter().filter(|m| on && is_down(m.0 as u32)).map(|m| m.1).sum();
    // Turning Aurora Vision on or off comes here too, with that hotkey still down.
    let down = hotkeys.iter().map(|h| h.1.vk).find(|key| is_down(*key)).map(|key| key as u16);
    KEYS.set(Keys { wanted: hotkeys.iter().map(|(id, k)| (*id, k.modifiers, k.vk)).collect(), held, down });
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { window } else { HWND::default() },
    };
    if let Err(e) = unsafe { RegisterRawInputDevices(&[keyboard], size_of::<RAWINPUTDEVICE>() as u32) }
        && on
    {
        crate::log(&format!("Hotkeys in games: {}", e.message()));
    }
}

/// The command for a WM_INPUT message, if it is a hotkey.
pub fn heard(input: LPARAM) -> Option<usize> {
    let (mut raw, mut size) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
    let header = size_of::<RAWINPUTHEADER>() as u32;
    let read = unsafe { GetRawInputData(HRAWINPUT(input.0 as _), RID_INPUT, Some(&mut raw as *mut _ as _), &mut size, header) };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    let key = unsafe { raw.data.keyboard };
    let id = KEYS.with_borrow_mut(|k| k.next(key.VKey, key.Flags as u32 & RI_KEY_BREAK != 0))?;
    is_new(id, true).then_some(id)
}

/// Whether a hotkey was not heard the other way already.
pub fn is_new(id: usize, direct: bool) -> bool {
    // When it was pressed, not when it is looked at: saving a replay can hold up the messages after it.
    let time = unsafe { GetMessageTime() };
    ONCE.with_borrow_mut(|o| o.is_new(id, direct, time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_are_heard_once_for_each_press() {
        let (ctrl, shift, f10, w) = (0x11, 0x10, 0x79, 0x57);
        let mut k = Keys { wanted: vec![(1, 2, 0x79), (2, 6, 0x79), (3, 0, 0x21)], ..Default::default() };
        assert_eq!(k.next(f10, false), None, "without Ctrl");
        k.next(f10, true);
        k.next(ctrl, false);
        assert_eq!(k.next(w, false), None, "another key");
        assert_eq!(k.next(f10, false), Some(1));
        assert_eq!(k.next(f10, false), None, "still down");
        k.next(f10, true);
        assert_eq!(k.next(f10, false), Some(1), "again");
        k.next(f10, true);
        k.next(shift, false);
        assert_eq!(k.next(f10, false), Some(2), "the one with Shift goes first");
        k.next(ctrl, true);
        assert_eq!(k.next(0x21, false), Some(3), "Shift to run");
        k.next(0x21, true);
        k.next(0x12, false);
        assert_eq!(k.next(0x21, false), None, "not with Alt");
    }

    #[test]
    fn a_press_heard_both_ways_counts_once() {
        let mut o = Once::default();
        assert!(o.is_new(1, true, 1000));
        assert!(!o.is_new(1, false, 1002));
        assert!(!o.is_new(1, false, 1150) && o.is_new(1, true, 1150), "a quick second press");
        assert!(o.is_new(1, false, 9000), "only the usual way");
        assert!(o.is_new(2, true, 9001), "another hotkey");
    }
}
