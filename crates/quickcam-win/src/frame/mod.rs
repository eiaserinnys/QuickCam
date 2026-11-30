//! 녹화할 곳을 두른 틀. 가운데는 창이 없는 곳이라 클릭이 아래 창으로 간다.
//! 가장자리를 끌어 옮기고, 모서리와 변 가운데의 손잡이를 끌어 크기를 바꾼다.

mod shape;

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, InvalidateRect, RGN_DIFF, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    KillTimer, LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetCursor, SetTimer, SetWindowPos, ShowWindow,
    TranslateMessage, WM_APP, WM_CAPTURECHANGED, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

use self::shape::{Drag, dragged_region, paint, zone_at};
use crate::recorder::Target;
use crate::screen::{self, Rect};

#[derive(Clone, Copy, Debug)]
pub struct FrameStyle {
    pub color: [u8; 3],
    pub paused_color: [u8; 3],
    pub handle_color: [u8; 3],
    /// 아래 길이는 100% 배율의 화소다.
    pub thickness: i32,
    pub corner: i32,
    pub middle: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameEvent {
    /// 녹화할 곳이 옮겨졌거나 크기가 바뀌었다.
    Changed(Rect),
    TargetClosed,
}

enum Command {
    Target(Target),
    Locked(bool),
    Paused(bool),
    Visible(bool),
    Excluded(bool),
    Quit,
}

pub struct RecordFrame {
    commands: Sender<Command>,
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl RecordFrame {
    pub fn spawn(
        style: FrameStyle,
        target: Target,
        on_event: impl Fn(FrameEvent) + Send + 'static,
    ) -> Result<Self> {
        let (commands, receiver) = mpsc::channel();
        let (ready, created) = mpsc::channel();
        let thread =
            thread::spawn(move || run(style, target, Box::new(on_event), receiver, &ready));
        let hwnd = created
            .recv()
            .map_err(|_| anyhow!("녹화 틀을 만들지 못했습니다"))?;
        let frame = Self {
            commands,
            hwnd,
            thread: Some(thread),
        };
        frame.wake();
        Ok(frame)
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn set_target(&self, target: Target) {
        self.send(Command::Target(target));
    }

    /// 잠그면 끌어도 옮겨지지 않는다(녹화 중).
    pub fn set_locked(&self, locked: bool) {
        self.send(Command::Locked(locked));
    }

    pub fn set_paused(&self, paused: bool) {
        self.send(Command::Paused(paused));
    }

    pub fn set_visible(&self, visible: bool) {
        self.send(Command::Visible(visible));
    }

    pub fn set_excluded(&self, excluded: bool) {
        self.send(Command::Excluded(excluded));
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.wake();
        }
    }

    fn wake(&self) {
        let _ = unsafe {
            PostMessageW(
                Some(screen::handle(self.hwnd)),
                WM_APP,
                WPARAM(0),
                LPARAM(0),
            )
        };
    }
}

impl Drop for RecordFrame {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    style: FrameStyle,
    target: Target,
    region: Rect,
    outer: Rect,
    scale: f32,
    locked: bool,
    paused: bool,
    visible: bool,
    target_lost: bool,
    drag: Option<Drag>,
    commands: Receiver<Command>,
    on_event: Box<dyn Fn(FrameEvent) + Send>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

const FOLLOW_TIMER: usize = 1;

fn run(
    style: FrameStyle,
    target: Target,
    on_event: Box<dyn Fn(FrameEvent) + Send>,
    commands: Receiver<Command>,
    ready: &Sender<isize>,
) {
    let created = unsafe {
        GetModuleHandleW(None).and_then(|instance| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: w!("QuickCamFrame"),
                ..Default::default()
            };
            // 두 번째부터는 이미 등록돼 있어 0이 돌아온다.
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("QuickCamFrame"),
                w!("QuickCam frame"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
        })
    };
    let Ok(hwnd) = created else {
        return;
    };
    screen::set_capture_excluded(hwnd.0 as isize, true);
    STATE.with_borrow_mut(|state| {
        *state = Some(State {
            style,
            target,
            region: Rect::default(),
            outer: Rect::default(),
            scale: 1.0,
            locked: false,
            paused: false,
            visible: true,
            target_lost: false,
            drag: None,
            commands,
            on_event,
        });
    });
    apply_target(hwnd, target);
    let _ = ready.send(hwnd.0 as isize);
    unsafe {
        SetTimer(Some(hwnd), FOLLOW_TIMER, 50, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    STATE.with_borrow_mut(|state| *state = None);
}

/// 창을 다루는 Win32 호출은 안에서 다시 이 프로시저를 부르므로, 상태를 빌린 채 부르지 않는다.
fn with_state<R>(action: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with_borrow_mut(|state| state.as_mut().map(action))
}

fn apply_target(hwnd: HWND, target: Target) {
    let region = match target {
        Target::Region(region) => Some(region),
        Target::Window(window) => screen::window_rect(window),
    };
    with_state(|state| {
        state.target = target;
        state.target_lost = false;
    });
    if let Some(region) = region {
        place(hwnd, region);
    }
    show(hwnd);
}

fn show(hwnd: HWND) {
    let visible = with_state(|state| {
        state.visible
            && match state.target {
                Target::Region(_) => true,
                Target::Window(window) => {
                    screen::window_exists(window) && !screen::window_minimized(window)
                }
            }
    });
    let _ = unsafe {
        ShowWindow(
            hwnd,
            if visible == Some(true) {
                SW_SHOWNOACTIVATE
            } else {
                SW_HIDE
            },
        )
    };
}

/// 틀은 녹화할 곳 바깥에 두른다. 바깥에 화면이 없는 변만 안쪽에 그린다(녹화에는 찍히지 않는다).
fn place(hwnd: HWND, region: Rect) {
    let Ok(monitor) = screen::monitor_for(region) else {
        return;
    };
    let Some((outer, inner)) = with_state(|state| {
        let thickness = (state.style.thickness as f32 * monitor.scale).round() as i32;
        let screen = monitor.rect;
        let side = |outside: bool| if outside { thickness } else { 0 };
        let left = side(region.x - thickness >= screen.x);
        let top = side(region.y - thickness >= screen.y);
        let right = side(region.right() + thickness <= screen.right());
        let bottom = side(region.bottom() + thickness <= screen.bottom());
        let outer = Rect {
            x: region.x - left,
            y: region.y - top,
            width: region.width + left + right,
            height: region.height + top + bottom,
        };
        let inner = RECT {
            left: thickness,
            top: thickness,
            right: outer.width - thickness,
            bottom: outer.height - thickness,
        };
        state.region = region;
        state.outer = outer;
        state.scale = monitor.scale;
        (outer, inner)
    }) else {
        return;
    };
    unsafe {
        let ring = CreateRectRgn(0, 0, outer.width, outer.height);
        let hole = CreateRectRgn(inner.left, inner.top, inner.right, inner.bottom);
        CombineRgn(Some(ring), Some(ring), Some(hole), RGN_DIFF);
        let _ = DeleteObject(hole.into());
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            outer.x,
            outer.y,
            outer.width,
            outer.height,
            SWP_NOACTIVATE,
        );
        // 이 뒤로 영역은 윈도우가 가진다.
        SetWindowRgn(hwnd, Some(ring), true);
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

fn cursor_position() -> POINT {
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

fn draggable(state: &State) -> bool {
    !state.locked && matches!(state.target, Target::Region(_))
}

fn handle_commands(hwnd: HWND) {
    while let Some(command) = with_state(|state| state.commands.try_recv().ok()).flatten() {
        match command {
            Command::Target(target) => apply_target(hwnd, target),
            Command::Locked(locked) => {
                with_state(|state| state.locked = locked);
                let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            }
            Command::Paused(paused) => {
                with_state(|state| state.paused = paused);
                let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            }
            Command::Visible(visible) => {
                with_state(|state| state.visible = visible);
                show(hwnd);
            }
            Command::Excluded(excluded) => {
                screen::set_capture_excluded(hwnd.0 as isize, excluded);
            }
            Command::Quit => {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
        }
    }
}

fn follow_window(hwnd: HWND) {
    let Some((Target::Window(window), previous, lost, visible)) =
        with_state(|state| (state.target, state.region, state.target_lost, state.visible))
    else {
        return;
    };
    if !screen::window_exists(window) {
        if !lost {
            with_state(|state| {
                state.target_lost = true;
                (state.on_event)(FrameEvent::TargetClosed);
            });
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        return;
    }
    if !visible || screen::window_minimized(window) {
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        return;
    }
    if let Some(region) = screen::window_rect(window) {
        if region != previous {
            place(hwnd, region);
            with_state(|state| (state.on_event)(FrameEvent::Changed(region)));
        }
        show(hwnd);
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_APP => handle_commands(hwnd),
        WM_TIMER => follow_window(hwnd),
        WM_PAINT => paint(hwnd),
        WM_LBUTTONDOWN => {
            let at = cursor_position();
            let started = with_state(|state| {
                if !draggable(state) {
                    return false;
                }
                let zone = zone_at(state, at.x - state.outer.x, at.y - state.outer.y);
                state.drag = Some(Drag {
                    zone,
                    from: at,
                    region: state.region,
                });
                true
            });
            if started == Some(true) {
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_MOUSEMOVE => {
            let region = with_state(|state| {
                state
                    .drag
                    .as_ref()
                    .map(|drag| dragged_region(drag, cursor_position(), state.region))
                    .filter(|&region| region != state.region)
            })
            .flatten();
            if let Some(region) = region {
                place(hwnd, region);
                with_state(|state| {
                    state.target = Target::Region(region);
                    (state.on_event)(FrameEvent::Changed(region));
                });
            }
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
        }
        WM_CAPTURECHANGED => {
            with_state(|state| state.drag = None);
        }
        WM_SETCURSOR => {
            let at = cursor_position();
            let cursor = with_state(|state| {
                if !draggable(state) {
                    return IDC_ARROW;
                }
                let zone = state.drag.as_ref().map_or_else(
                    || zone_at(state, at.x - state.outer.x, at.y - state.outer.y),
                    |drag| drag.zone,
                );
                match (zone.x, zone.y) {
                    (0, 0) => IDC_SIZEALL,
                    (0, _) => IDC_SIZENS,
                    (_, 0) => IDC_SIZEWE,
                    (x, y) if x == y => IDC_SIZENWSE,
                    _ => IDC_SIZENESW,
                }
            })
            .unwrap_or(IDC_ARROW);
            if let Ok(cursor) = unsafe { LoadCursorW(None, cursor) } {
                unsafe { SetCursor(Some(cursor)) };
                return LRESULT(1);
            }
        }
        WM_DESTROY => unsafe {
            let _ = KillTimer(Some(hwnd), FOLLOW_TIMER);
            PostQuitMessage(0);
        },
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}
