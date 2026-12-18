//! Synthetic keyboard input for verified paste after restoring the previous foreground window.

#![allow(unsafe_code)]

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_V,
};

use super::windows::{focus_window, foreground_window};

fn key(vk: u16, up: bool, extended: bool) -> INPUT {
    let mut flags = 0u32;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn release_held_modifiers(inputs: &mut Vec<INPUT>, vks: &[(u16, bool)]) {
    for &(vk, extended) in vks {
        // SAFETY: plain key-state query.
        let down = unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        if down {
            inputs.push(key(vk, true, extended));
        }
    }
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: `inputs` is a valid slice of INPUT structures for the duration of the call.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows blocked synthetic input (the target may be elevated)".to_owned())
    }
}

/// Restore `previous` to the foreground, verify it, then synthesize Ctrl+V. When `cursor_left`
/// is nonzero, Left-arrow presses follow so a snippet's `{cursor}` lands correctly.
pub fn paste_after_restore(previous: isize, cursor_left: usize) -> Result<(), String> {
    if previous == 0 {
        return Err("no previous window to paste into".to_owned());
    }
    focus_window(previous)?;
    let mut verified = false;
    for _ in 0..12 {
        if foreground_window() == previous {
            verified = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !verified {
        return Err("the previous window did not regain focus".to_owned());
    }
    // Give the target a moment to process its activation before the chord arrives.
    std::thread::sleep(std::time::Duration::from_millis(28));
    // Release any physically held Shift/Alt/Win modifiers so Ctrl+V is not mutated.
    let mut chord = Vec::with_capacity(10);
    release_held_modifiers(
        &mut chord,
        &[
            (VK_LSHIFT, false),
            (VK_RSHIFT, false),
            (VK_LMENU, false),
            (VK_RMENU, true),
            (VK_LWIN, true),
            (VK_RWIN, true),
        ],
    );
    chord.extend([
        key(VK_CONTROL, false, false),
        key(VK_V, false, false),
        key(VK_V, true, false),
        key(VK_CONTROL, true, false),
    ]);
    send(&chord)?;
    let steps = cursor_left.min(200);
    if steps > 0 {
        std::thread::sleep(std::time::Duration::from_millis(45));
        for _ in 0..steps {
            if foreground_window() != previous {
                return Err("focus changed before finishing cursor movement".to_owned());
            }
            let pair = [key(VK_LEFT, false, true), key(VK_LEFT, true, true)];
            send(&pair)?;
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    Ok(())
}
