//! 모니터, 창, 화면 찍기. 좌표는 모두 가상 데스크톱의 물리 화소다.

use std::ffi::c_void;
use std::path::Path;

use anyhow::{Result, ensure};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, CreateRoundRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY,
    SelectObject, SetWindowRgn,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetCursorPos, GetSystemMetrics, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible,
    MONITORINFOF_PRIMARY, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WindowFromPoint,
};
use windows::core::{BOOL, HSTRING};

/// 녹화 영역의 가장 짧은 변.
pub const MIN_SIDE: i32 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn overlap(self, other: Self) -> i64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        i64::from(width.max(0)) * i64::from(height.max(0))
    }

    /// 크기를 `bounds`에 맞게 줄이고 안으로 옮긴다.
    pub fn clamped_into(self, bounds: Self) -> Self {
        let width = self.width.clamp(MIN_SIDE.min(bounds.width), bounds.width);
        let height = self
            .height
            .clamp(MIN_SIDE.min(bounds.height), bounds.height);
        Self {
            x: self.x.clamp(bounds.x, bounds.right() - width),
            y: self.y.clamp(bounds.y, bounds.bottom() - height),
            width,
            height,
        }
    }

    pub(crate) fn from_win32(rect: RECT) -> Self {
        Self {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub(crate) handle: isize,
    pub rect: Rect,
    /// 작업 표시줄을 뺀 곳.
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(handle, &mut info) }.as_bool() {
            let (mut dpi_x, mut dpi_y) = (96, 96);
            let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            list.push(Monitor {
                handle: handle.0 as isize,
                rect: Rect::from_win32(info.rcMonitor),
                work: Rect::from_win32(info.rcWork),
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                scale: dpi_x as f32 / 96.0,
            });
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize)) };
    list
}

pub fn primary_monitor() -> Result<Monitor> {
    let list = monitors();
    list.iter()
        .find(|monitor| monitor.primary)
        .or_else(|| list.first())
        .copied()
        .ok_or_else(|| anyhow::anyhow!("모니터를 찾지 못했습니다"))
}

/// 가장 많이 겹치는 모니터. 겹치는 곳이 없으면 주 모니터.
pub fn monitor_for(rect: Rect) -> Result<Monitor> {
    monitors()
        .into_iter()
        .filter(|monitor| monitor.rect.overlap(rect) > 0)
        .max_by_key(|monitor| monitor.rect.overlap(rect))
        .map_or_else(primary_monitor, Ok)
}

/// 끌어 옮긴 곳이 놓일 모니터. 어느 화면에도 걸치지 않게 멀리 끌면 지금 있는 모니터다.
/// 주 모니터로 튀지 않는다.
pub fn monitor_for_drag(dragged: Rect, current: Rect) -> Result<Monitor> {
    let on_screen = monitors()
        .iter()
        .any(|monitor| monitor.rect.overlap(dragged) > 0);
    monitor_for(if on_screen { dragged } else { current })
}

pub fn virtual_screen() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

/// 위에서 아래 순서의 BGRA.
pub struct Bitmap {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

impl Bitmap {
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
        let at = ((y * self.width + x) * 4) as usize;
        [self.bgra[at + 2], self.bgra[at + 1], self.bgra[at]]
    }

    pub fn rgba(&self) -> Vec<u8> {
        self.bgra
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect()
    }
}

pub(crate) fn dib_info(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn capture_screen(area: Rect) -> Result<Bitmap> {
    ensure!(area.width > 0 && area.height > 0, "찍을 곳이 없습니다");
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let result = CreateDIBSection(
            Some(screen),
            &dib_info(area.width, area.height),
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )
        .and_then(|bitmap| {
            let previous = SelectObject(memory, bitmap.into());
            let copied = BitBlt(
                memory,
                0,
                0,
                area.width,
                area.height,
                Some(screen),
                area.x,
                area.y,
                SRCCOPY | CAPTUREBLT,
            );
            let length = area.width as usize * area.height as usize * 4;
            let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec();
            SelectObject(memory, previous);
            let _ = DeleteObject(bitmap.into());
            copied.map(|()| Bitmap {
                width: area.width,
                height: area.height,
                bgra,
            })
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        Ok(result?)
    }
}

pub(crate) fn handle(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

pub fn window_exists(hwnd: isize) -> bool {
    unsafe { IsWindow(Some(handle(hwnd))) }.as_bool()
}

pub fn window_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(handle(hwnd)) }.as_bool()
}

/// 그림자를 뺀, 눈에 보이는 창의 사각형.
pub fn window_rect(hwnd: isize) -> Option<Rect> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            handle(hwnd),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .or_else(|_| GetWindowRect(handle(hwnd), &mut rect))
        .ok()?;
    }
    Some(Rect::from_win32(rect))
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub rect: Rect,
    pub title: String,
}

/// 고를 수 있는 창. 위에 있는 것부터이며 이 프로세스의 창은 뺀다.
pub fn pickable_windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<WindowInfo>) };
        let raw = hwnd.0 as isize;
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
        let mut cloaked = 0u32;
        let _ = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
        };
        if !unsafe { IsWindowVisible(hwnd) }.as_bool()
            || window_minimized(raw)
            || cloaked != 0
            || process == unsafe { GetCurrentProcessId() }
        {
            return true.into();
        }
        let mut text = [0u16; 512];
        let length = unsafe { GetClassNameW(hwnd, &mut text) }.max(0) as usize;
        let class = String::from_utf16_lossy(&text[..length]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return true.into();
        }
        let length = unsafe { GetWindowTextW(hwnd, &mut text) }.max(0) as usize;
        let title = String::from_utf16_lossy(&text[..length]);
        if let Some(rect) = window_rect(raw)
            && !title.is_empty()
            && rect.width >= MIN_SIDE
            && rect.height >= MIN_SIDE
        {
            list.push(WindowInfo {
                hwnd: raw,
                rect,
                title,
            });
        }
        true.into()
    }
    let mut list: Vec<WindowInfo> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

/// 그 점에서 마우스를 받는 맨 위 창.
pub fn window_at(x: i32, y: i32) -> Option<isize> {
    let found = unsafe { WindowFromPoint(POINT { x, y }) };
    (!found.is_invalid()).then_some(found.0 as isize)
}

pub fn place_window(hwnd: isize, rect: Rect) {
    let _ = unsafe {
        SetWindowPos(
            handle(hwnd),
            Some(HWND_TOPMOST),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_SHOWWINDOW,
        )
    };
}

pub fn set_window_title(hwnd: isize, title: &str) {
    let _ = unsafe { SetWindowTextW(handle(hwnd), &HSTRING::from(title)) };
}

pub fn window_size(hwnd: isize) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(handle(hwnd), &mut rect) }.ok()?;
    Some((rect.right - rect.left, rect.bottom - rect.top))
}

/// 창을 모서리가 둥근 사각형으로 자른다. `None`이면 원래 모양으로 되돌린다.
pub fn shape_window(hwnd: isize, radius: Option<i32>) {
    let region = radius
        .zip(window_size(hwnd))
        .map(|(radius, (width, height))| unsafe {
            CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2)
        });
    // 성공하면 영역은 윈도우가 가진다.
    unsafe { SetWindowRgn(handle(hwnd), region, true) };
}

/// 녹화와 화면 찍기에서 이 창을 뺀다(Windows 10 2004부터).
pub fn set_capture_excluded(hwnd: isize, excluded: bool) -> bool {
    let affinity = if excluded {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    unsafe { SetWindowDisplayAffinity(handle(hwnd), affinity) }.is_ok()
}

/// 창 안쪽 왼쪽 위의 화면 좌표.
pub fn client_origin(hwnd: isize) -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { ClientToScreen(handle(hwnd), &mut point) }
        .as_bool()
        .then_some((point.x, point.y))
}

/// 마우스 커서의 화면 좌표.
pub fn cursor_position() -> (i32, i32) {
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

pub fn move_window(hwnd: isize, x: i32, y: i32) {
    let _ = unsafe {
        SetWindowPos(
            handle(hwnd),
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// 파일 이름에 쓸 지금 시각.
pub fn timestamp_name() -> String {
    let time = unsafe { GetLocalTime() };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    )
}

/// 탐색기에서 파일을 고른 채 연다.
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()?;
    Ok(())
}
