//! Step 1.2. `(virtual key, modifiers) -> Option<Cmd>` for every key of `VP:428-456`, by virtual-key code and not by character, so it
//! works in any keyboard layout (the mockup compares characters, which a Russian layout would defeat). Tested without a window.
//!
//! Modifiers: Shift widens the arrow jumps to 30 s and changes nothing else of the letter, arrow and Space keys. With Shift the digit
//! and punctuation keys are other characters in the mockup (`!`, `{`, `<`), so they map to nothing. With Ctrl or Alt held nothing is
//! the model's except `Ctrl+M` (mini); the view handles Ctrl+O and Ctrl+Shift+O for its native pickers before asking this mapper.
use winrust_ui::frame::Mods;

use crate::types::{Cmd, Side, rule};

const SPACE: u32 = 0x20;
const END: u32 = 0x23;
const HOME: u32 = 0x24;
const LEFT: u32 = 0x25;
const UP: u32 = 0x26;
const RIGHT: u32 = 0x27;
const DOWN: u32 = 0x28;
const ESCAPE: u32 = 0x1B;
const KEY_0: u32 = 0x30;
const KEY_9: u32 = 0x39;
const KEY_C: u32 = 0x43;
const KEY_F: u32 = 0x46;
const KEY_I: u32 = 0x49;
const KEY_K: u32 = 0x4B;
const KEY_L: u32 = 0x4C;
const KEY_M: u32 = 0x4D;
const KEY_N: u32 = 0x4E;
const KEY_P: u32 = 0x50;
const KEY_Q: u32 = 0x51;
const KEY_S: u32 = 0x53;
const NUMPAD_0: u32 = 0x60;
const NUMPAD_9: u32 = 0x69;
const OEM_COMMA: u32 = 0xBC;
const OEM_PERIOD: u32 = 0xBE;
/// `[` and `]` on a US keyboard.
const OEM_4: u32 = 0xDB;
const OEM_6: u32 = 0xDD;

/// What the key `vk` does with `mods` held (`alt` comes apart from `Mods`, the host's own type), or `None` when it is not the player's.
pub fn command(vk: u32, mods: Mods, alt: bool) -> Option<Cmd> {
    if alt || (mods.ctrl && vk != KEY_M) {
        return None;
    }
    let jump = if mods.shift { rule::JUMP_LONG } else { rule::JUMP };
    let step = rule::VOLUME_STEP as i32;
    Some(match vk {
        SPACE | KEY_K => Cmd::PlayPause,
        LEFT => Cmd::Jump(-jump),
        RIGHT => Cmd::Jump(jump),
        UP => Cmd::VolumeStep(step),
        DOWN => Cmd::VolumeStep(-step),
        KEY_M if mods.ctrl => Cmd::ToggleMini,
        KEY_M => Cmd::ToggleMute,
        KEY_F => Cmd::ToggleFull,
        ESCAPE => Cmd::Escape,
        KEY_C => Cmd::CycleSubs,
        KEY_Q => Cmd::ToggleSide(Side::Queue),
        KEY_I => Cmd::ToggleSide(Side::Details),
        KEY_N => Cmd::Next,
        KEY_P => Cmd::Prev,
        KEY_S => Cmd::SaveFrame,
        KEY_L => Cmd::ToggleLoop,
        HOME => Cmd::SeekStart,
        END => Cmd::SeekEnd,
        // punctuation and digits: the shifted key is another character
        _ if mods.shift => return None,
        OEM_4 => Cmd::SpeedStep(-1),
        OEM_6 => Cmd::SpeedStep(1),
        OEM_COMMA => Cmd::FrameStep(-1),
        OEM_PERIOD => Cmd::FrameStep(1),
        KEY_0..=KEY_9 => Cmd::SeekTenth((vk - KEY_0) as u8),
        NUMPAD_0..=NUMPAD_9 => Cmd::SeekTenth((vk - NUMPAD_0) as u8),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { ctrl: false, shift: false };
    const SHIFT: Mods = Mods { ctrl: false, shift: true };
    const CTRL: Mods = Mods { ctrl: true, shift: false };

    fn plain(vk: u32) -> Option<Cmd> {
        command(vk, NONE, false)
    }

    #[test]
    fn transport_keys() {
        assert_eq!(plain(0x20), Some(Cmd::PlayPause)); // Space
        assert_eq!(plain(0x4B), Some(Cmd::PlayPause)); // K
        assert_eq!(plain(0x25), Some(Cmd::Jump(-10.0)));
        assert_eq!(plain(0x27), Some(Cmd::Jump(10.0)));
        assert_eq!(command(0x25, SHIFT, false), Some(Cmd::Jump(-30.0)));
        assert_eq!(command(0x27, SHIFT, false), Some(Cmd::Jump(30.0)));
        assert_eq!(plain(0x24), Some(Cmd::SeekStart)); // Home
        assert_eq!(plain(0x23), Some(Cmd::SeekEnd)); // End
        assert_eq!(plain(0x4E), Some(Cmd::Next)); // N
        assert_eq!(plain(0x50), Some(Cmd::Prev)); // P
        assert_eq!(plain(0xDB), Some(Cmd::SpeedStep(-1))); // [
        assert_eq!(plain(0xDD), Some(Cmd::SpeedStep(1))); // ]
        assert_eq!(plain(0xBC), Some(Cmd::FrameStep(-1))); // ,
        assert_eq!(plain(0xBE), Some(Cmd::FrameStep(1))); // .
        assert_eq!(plain(0x4C), Some(Cmd::ToggleLoop)); // L
    }

    #[test]
    fn volume_and_panel_keys() {
        assert_eq!(plain(0x26), Some(Cmd::VolumeStep(5)));
        assert_eq!(plain(0x28), Some(Cmd::VolumeStep(-5)));
        assert_eq!(command(0x26, SHIFT, false), Some(Cmd::VolumeStep(5)));
        assert_eq!(plain(0x4D), Some(Cmd::ToggleMute)); // M
        assert_eq!(command(0x4D, CTRL, false), Some(Cmd::ToggleMini)); // Ctrl+M
        assert_eq!(plain(0x46), Some(Cmd::ToggleFull)); // F
        assert_eq!(plain(0x1B), Some(Cmd::Escape));
        assert_eq!(plain(0x43), Some(Cmd::CycleSubs)); // C
        assert_eq!(plain(0x51), Some(Cmd::ToggleSide(Side::Queue))); // Q
        assert_eq!(plain(0x49), Some(Cmd::ToggleSide(Side::Details))); // I
        assert_eq!(plain(0x53), Some(Cmd::SaveFrame)); // S
    }

    #[test]
    fn digits_are_tenths_on_both_rows() {
        for n in 0..=9u32 {
            assert_eq!(plain(0x30 + n), Some(Cmd::SeekTenth(n as u8)));
            assert_eq!(plain(0x60 + n), Some(Cmd::SeekTenth(n as u8)));
        }
        // the codes just outside the two rows are not digits
        assert_eq!(plain(0x2F), None);
        assert_eq!(plain(0x3A), None);
        assert_eq!(plain(0x6A), None); // numpad *
    }

    #[test]
    fn keys_that_are_not_the_players_map_to_nothing() {
        // the table holds codes, not characters: the key that types "л" on a Russian layout is VK_K and plays, whatever it prints
        assert_eq!(plain(0x41), None); // A
        assert_eq!(plain(0x5A), None); // Z
        assert_eq!(plain(0x09), None); // Tab is the host's focus key
        assert_eq!(plain(0x0D), None); // Enter likewise
        assert_eq!(plain(0x70), None); // F1
    }

    #[test]
    fn modifiers_that_belong_to_the_system_are_left_alone() {
        assert_eq!(command(0x25, NONE, true), None); // Alt+Left
        assert_eq!(command(0x4D, NONE, true), None); // Alt+M
        assert_eq!(command(0x46, CTRL, false), None); // Ctrl+F
        assert_eq!(command(0x20, CTRL, false), None); // Ctrl+Space
        assert_eq!(command(0x43, CTRL, false), None); // Ctrl+C is the copy of the system
        assert_eq!(command(0x31, CTRL, false), None); // Ctrl+1
        // a shifted digit or punctuation key is another character in the mockup
        assert_eq!(command(0x31, SHIFT, false), None); // Shift+1 is "!"
        assert_eq!(command(0xDB, SHIFT, false), None); // Shift+[ is "{"
        assert_eq!(command(0xBC, SHIFT, false), None); // Shift+, is "<"
        // letters and Space accept Shift, as the mockup's `K` and `F` do
        assert_eq!(command(0x4B, SHIFT, false), Some(Cmd::PlayPause));
        assert_eq!(command(0x46, SHIFT, false), Some(Cmd::ToggleFull));
    }
}
