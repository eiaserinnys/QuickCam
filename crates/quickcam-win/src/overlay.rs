//! 영역과 창 고르기. 화면을 얼린 그림을 어둡게 깔고, 고르는 곳만 원래 밝기로 보인다.

use std::cell::RefCell;
use std::ffi::c_void;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FillRect,
    GetStockObject, GetTextExtentPoint32W, HBITMAP, HDC, HFONT, InvalidateRect, NULL_PEN,
    PAINTSTRUCT, RoundRect, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    IDC_CROSS, IDC_HAND, LoadCursorW, MSG, RegisterClassW, SetCursor, SetForegroundWindow,
    TranslateMessage, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::screen::{self, Monitor, Rect, WindowInfo};

#[derive(Clone, Copy, Debug)]
pub struct OverlayStyle {
    pub accent: [u8; 3],
    pub label: [u8; 3],
    pub label_text: [u8; 3],
    /// 고르지 않은 곳의 밝기(%).
    pub dim_percent: u32,
    /// 아래 길이는 100% 배율의 화소다.
    pub outline: i32,
    pub font_size: i32,
    pub label_height: i32,
    pub padding: i32,
    pub gap: i32,
    /// GDI 글꼴 이름.
    pub font: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    Region,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    Region(Rect),
    Window(isize),
    Cancelled,
}

struct Canvas {
    context: HDC,
    bitmap: HBITMAP,
}

impl Canvas {
    fn new(width: i32, height: i32, bgra: Option<&[u8]>) -> Result<Self> {
        unsafe {
            let context = CreateCompatibleDC(None);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                None,
                &screen::dib_info(width, height),
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )?;
            if let Some(bgra) = bgra {
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
            }
            SelectObject(context, bitmap.into());
            Ok(Self { context, bitmap })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.context);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

struct Highlight {
    rect: Rect,
    label: String,
}

struct State {
    mode: PickMode,
    style: OverlayStyle,
    origin: Rect,
    bright: Canvas,
    dimmed: Canvas,
    back: Canvas,
    monitors: Vec<Monitor>,
    windows: Vec<WindowInfo>,
    drag: Option<(POINT, Monitor)>,
    highlight: Option<Highlight>,
    result: Option<Picked>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(action: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with_borrow_mut(|state| state.as_mut().map(action))
}

/// 고를 때까지 막힌다. 자기 메시지 루프를 도므로 화면 스레드가 아닌 새 스레드에서 부른다.
pub fn pick(mode: PickMode, style: OverlayStyle) -> Result<Picked> {
    let origin = screen::virtual_screen();
    let windows = screen::pickable_windows();
    let shot = screen::capture_screen(origin)?;
    let mut dark = shot.bgra.clone();
    for value in &mut dark {
        *value = (u32::from(*value) * style.dim_percent / 100) as u8;
    }
    let state = State {
        mode,
        style,
        origin,
        bright: Canvas::new(origin.width, origin.height, Some(&shot.bgra))?,
        dimmed: Canvas::new(origin.width, origin.height, Some(&dark))?,
        back: Canvas::new(origin.width, origin.height, None)?,
        monitors: screen::monitors(),
        windows,
        drag: None,
        highlight: None,
        result: None,
    };
    STATE.with_borrow_mut(|slot| *slot = Some(state));
    let result = run(origin);
    STATE.with_borrow_mut(|slot| *slot = None);
    result
}

fn run(origin: Rect) -> Result<Picked> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: w!("QuickCamPicker"),
            ..Default::default()
        };
        // 두 번째부터는 이미 등록돼 있어 0이 돌아온다.
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("QuickCamPicker"),
            PCWSTR::null(),
            WS_POPUP | WS_VISIBLE,
            origin.x,
            origin.y,
            origin.width,
            origin.height,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .context("고르기 화면을 열지 못했습니다")?;
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        point_at(hwnd);
        let mut message = MSG::default();
        let picked = loop {
            if let Some(result) = with_state(|state| state.result).flatten() {
                break result;
            }
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                break Picked::Cancelled;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        };
        let _ = DestroyWindow(hwnd);
        Ok(picked)
    }
}

fn cursor() -> POINT {
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

fn point_at(hwnd: HWND) {
    let at = cursor();
    with_state(|state| match state.mode {
        PickMode::Window => {
            state.highlight = state
                .windows
                .iter()
                .find(|window| window.rect.contains(at.x, at.y))
                .map(|window| Highlight {
                    rect: window.rect,
                    label: window.title.clone(),
                });
        }
        PickMode::Region => {
            if let Some((from, monitor)) = state.drag {
                let bounds = monitor.rect;
                let x = at.x.clamp(bounds.x, bounds.right());
                let y = at.y.clamp(bounds.y, bounds.bottom());
                let rect = Rect {
                    x: from.x.min(x),
                    y: from.y.min(y),
                    width: (from.x - x).abs(),
                    height: (from.y - y).abs(),
                };
                state.highlight = Some(Highlight {
                    rect,
                    label: format!("{}×{}", rect.width, rect.height),
                });
            }
        }
    });
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn color([r, g, b]: [u8; 3]) -> COLORREF {
    COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16)
}

/// 알약 모양 바탕에 한 줄 글. `anchor`는 창 안 좌표다.
fn draw_label(
    state: &State,
    font: HFONT,
    scale: f32,
    text: &str,
    anchor: impl FnOnce(i32, i32) -> (i32, i32),
    max_width: i32,
) {
    let context = state.back.context;
    let scaled = |value: i32| (value as f32 * scale).round() as i32;
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let previous_font = SelectObject(context, font.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(context, &wide, &mut size);
        let height = scaled(state.style.label_height);
        let padding = scaled(state.style.padding);
        let width = (size.cx + 2 * padding).min(max_width.max(height * 3));
        let (x, y) = anchor(width, height);
        let brush = CreateSolidBrush(color(state.style.label));
        let previous_brush = SelectObject(context, brush.into());
        let previous_pen = SelectObject(context, GetStockObject(NULL_PEN));
        let _ = RoundRect(context, x, y, x + width + 1, y + height + 1, height, height);
        SelectObject(context, previous_pen);
        SelectObject(context, previous_brush);
        let _ = DeleteObject(brush.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, color(state.style.label_text));
        let mut area = RECT {
            left: x + padding,
            top: y,
            right: x + width - padding,
            bottom: y + height,
        };
        DrawTextW(
            context,
            &mut wide,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(context, previous_font);
    }
}

fn draw(state: &State) {
    let origin = state.origin;
    let (width, height) = (origin.width, origin.height);
    let back = state.back.context;
    let blit = |source: HDC, x: i32, y: i32, width: i32, height: i32| {
        let _ = unsafe { BitBlt(back, x, y, width, height, Some(source), x, y, SRCCOPY) };
    };
    blit(state.dimmed.context, 0, 0, width, height);

    let at = cursor();
    let monitor = state
        .monitors
        .iter()
        .find(|monitor| monitor.rect.contains(at.x, at.y))
        .or_else(|| state.monitors.first());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale;
    let scaled = |value: i32| (value as f32 * scale).round() as i32;
    let font = unsafe {
        CreateFontW(
            -scaled(state.style.font_size),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            Default::default(),
            Default::default(),
            ANTIALIASED_QUALITY,
            0,
            &HSTRING::from(state.style.font),
        )
    };
    let gap = scaled(state.style.gap);

    if let Some(highlight) = &state.highlight {
        let x = highlight.rect.x - origin.x;
        let y = highlight.rect.y - origin.y;
        let (w, h) = (highlight.rect.width, highlight.rect.height);
        blit(state.bright.context, x, y, w, h);
        let line = scaled(state.style.outline);
        let brush = unsafe { CreateSolidBrush(color(state.style.accent)) };
        for (left, top, right, bottom) in [
            (x, y, x + w, y + line),
            (x, y + h - line, x + w, y + h),
            (x, y, x + line, y + h),
            (x + w - line, y, x + w, y + h),
        ] {
            let area = RECT {
                left,
                top,
                right,
                bottom,
            };
            unsafe { FillRect(back, &area, brush) };
        }
        let _ = unsafe { DeleteObject(brush.into()) };
        let top = monitor.rect.y - origin.y;
        draw_label(
            state,
            font,
            scale,
            &highlight.label,
            |label_width, label_height| {
                let above = y - gap - label_height;
                let label_y = if above >= top { above } else { y + gap };
                (x.clamp(0, (width - label_width).max(0)), label_y)
            },
            w.min(scaled(480)),
        );
    }

    let hint = match state.mode {
        PickMode::Region => "끌어서 영역 고르기 · Esc 취소",
        PickMode::Window => "녹화할 창 누르기 · Esc 취소",
    };
    let left = monitor.rect.x - origin.x;
    let bottom = monitor.work.bottom() - origin.y;
    draw_label(
        state,
        font,
        scale,
        hint,
        |label_width, label_height| {
            (
                left + (monitor.rect.width - label_width) / 2,
                bottom - label_height - 2 * gap,
            )
        },
        monitor.rect.width,
    );
    let _ = unsafe { DeleteObject(font.into()) };
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let context = unsafe { BeginPaint(hwnd, &mut paint) };
            with_state(|state| {
                draw(state);
                let _ = unsafe {
                    BitBlt(
                        context,
                        0,
                        0,
                        state.origin.width,
                        state.origin.height,
                        Some(state.back.context),
                        0,
                        0,
                        SRCCOPY,
                    )
                };
            });
            let _ = unsafe { EndPaint(hwnd, &paint) };
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => point_at(hwnd),
        WM_LBUTTONDOWN => {
            point_at(hwnd);
            let at = cursor();
            let capturing = with_state(|state| match state.mode {
                PickMode::Window => {
                    let hwnd = state
                        .windows
                        .iter()
                        .find(|window| window.rect.contains(at.x, at.y))
                        .map(|window| window.hwnd);
                    state.result = hwnd.map(Picked::Window);
                    false
                }
                PickMode::Region => {
                    let monitor = state
                        .monitors
                        .iter()
                        .find(|monitor| monitor.rect.contains(at.x, at.y));
                    state.drag = monitor.map(|&monitor| (at, monitor));
                    state.drag.is_some()
                }
            });
            if capturing == Some(true) {
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_LBUTTONUP => {
            point_at(hwnd);
            with_state(|state| {
                let Some((_, monitor)) = state.drag.take() else {
                    return;
                };
                match state.highlight.take() {
                    // 끌지 않고 누르기만 한 것은 무시한다.
                    Some(highlight) if highlight.rect.width > 8 && highlight.rect.height > 8 => {
                        state.result =
                            Some(Picked::Region(highlight.rect.clamped_into(monitor.rect)));
                    }
                    _ => {}
                }
            });
            let _ = unsafe { ReleaseCapture() };
        }
        WM_RBUTTONDOWN => {
            with_state(|state| state.result = Some(Picked::Cancelled));
        }
        WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
            with_state(|state| state.result = Some(Picked::Cancelled));
        }
        WM_SETCURSOR => {
            let id = match with_state(|state| state.mode) {
                Some(PickMode::Window) => IDC_HAND,
                _ => IDC_CROSS,
            };
            if let Ok(cursor) = unsafe { LoadCursorW(None, id) } {
                unsafe { SetCursor(Some(cursor)) };
                return LRESULT(1);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}
