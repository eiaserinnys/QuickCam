//! 윈도우 전용 부분: 화면과 창, 녹화, PC 소리, mp4, 녹화 틀, 고르기 덮개.
#![cfg(windows)]

mod audio;
pub mod frame;
pub mod input;
pub mod mp4;
pub mod overlay;
mod recorder;
pub mod screen;
pub mod testbed;

pub use audio::AudioStatus;
pub use recorder::{Recorded, Recorder, Target};
pub use screen::Rect;

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// 화면 좌표를 물리 화소로 다루려면 창을 만들기 전에 불러야 한다.
pub fn init_process() {
    // 이미 정해져 있으면 실패하며, 그대로 두면 된다.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
