//! 시각 검수에서 실제 마우스와 키보드 입력을 넣는다.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

pub const ENTER: u16 = 0x0D;
pub const ESCAPE: u16 = 0x1B;
pub const DELETE: u16 = 0x2E;

pub fn move_cursor(x: i32, y: i32) {
    let _ = unsafe { SetCursorPos(x, y) };
}

pub fn left_button(down: bool) {
    send(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: if down {
                    MOUSEEVENTF_LEFTDOWN
                } else {
                    MOUSEEVENTF_LEFTUP
                },
                ..Default::default()
            },
        },
    });
}

pub fn press_key(key: u16) {
    // 앱 창은 스캔 코드로 키를 알아보므로 함께 넣는다. Delete는 확장 키다.
    let scan = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) } as u16;
    let extended = if key == DELETE {
        KEYEVENTF_EXTENDEDKEY
    } else {
        KEYBD_EVENT_FLAGS::default()
    };
    for flags in [extended, extended | KEYEVENTF_KEYUP] {
        send(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key),
                    wScan: scan,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        });
    }
}

fn send(input: INPUT) {
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}
