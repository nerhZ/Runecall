//! Synthetic keyboard input for verified paste after restoring the previous foreground window.

#![allow(unsafe_code)]

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_LEFT,
    VK_V,
};

use super::windows::{focus_window, foreground_window};

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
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
    let chord = [
        key(VK_CONTROL, false),
        key(VK_V, false),
        key(VK_V, true),
        key(VK_CONTROL, true),
    ];
    send(&chord)?;
    let steps = cursor_left.min(200);
    if steps > 0 {
        std::thread::sleep(std::time::Duration::from_millis(45));
        for _ in 0..steps {
            let pair = [key(VK_LEFT, false), key(VK_LEFT, true)];
            send(&pair)?;
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    Ok(())
}
