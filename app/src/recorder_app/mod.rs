//! 창 하나가 조작 막대, 편집기, 저장 창을 번갈아 맡는다.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use egui::ViewportCommand;
use quickcam_win::frame::{FrameEvent, RecordFrame};
use quickcam_win::overlay::{self, PickMode, Picked};
use quickcam_win::{AudioStatus, Recorder, Rect, Target, screen};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::bar::{BarAction, BarFocus, BarMode, BarModel};
use crate::editor::EditSession;
use crate::save_session::SaveSession;
use crate::save_view;
use crate::script::Drive;
use crate::theme;

mod placement;
mod review;

use placement::{BarDrag, BarSide, initial_region};

const DEFAULT_FPS: u32 = 30;

enum Mode {
    Ready,
    Picking(Receiver<Result<Picked>>),
    Recording(Recorder, PathBuf),
    Edit(Box<EditSession>),
    /// 저장 창. 편집기는 돌아갈 때까지 편집 상태를 갖고 있는다.
    Save(Box<SaveSession>, Box<EditSession>),
}

pub struct QuickCam {
    context: egui::Context,
    hwnd: Option<isize>,
    frame: RecordFrame,
    frame_events: Receiver<FrameEvent>,
    target: Target,
    /// 지금 녹화할 곳.
    region: Rect,
    /// 영역 녹화로 돌아올 때 쓰는 곳.
    area: Rect,
    bar: BarModel,
    mode: Mode,
    /// 막대나 창을 놓은 자리.
    placed: Option<(i32, i32)>,
    /// 마지막으로 그린 막대의 크기(pt).
    bar_size: egui::Vec2,
    /// 막대를 놓은 쪽.
    side: BarSide,
    /// 끌어 옮긴 뒤에도 지키는 쪽.
    bar_side: Option<BarSide>,
    bar_drag: Option<BarDrag>,
    /// 둥글게 자른 막대 창의 크기.
    shaped: Option<(i32, i32)>,
    minimized: bool,
    script: Option<Box<dyn Drive>>,
    /// 시각 검수 중에는 막대와 틀이 화면 찍기에 담겨야 한다.
    visual_check: bool,
}

impl QuickCam {
    pub fn new(context: egui::Context, script: Option<Box<dyn Drive>>) -> Result<Self> {
        theme::install(&context)?;
        let region = initial_region()?;
        let (send, frame_events) = mpsc::channel();
        let repaint = context.clone();
        let frame =
            RecordFrame::spawn(theme::frame_style(), Target::Region(region), move |event| {
                let _ = send.send(event);
                repaint.request_repaint();
            })?;
        if script.is_some() {
            // 시각 검수는 막대와 틀이 찍혀야 한다.
            frame.set_excluded(false);
        }
        let bar = BarModel {
            mode: BarMode::Ready,
            window_target: false,
            size_text: size_text(region),
            fps: DEFAULT_FPS,
            audio: true,
            movable: true,
            focus: Some(BarFocus::Record),
        };
        Ok(Self {
            context,
            hwnd: None,
            frame,
            frame_events,
            target: Target::Region(region),
            region,
            area: region,
            bar,
            mode: Mode::Ready,
            placed: None,
            bar_size: egui::Vec2::ZERO,
            side: BarSide::Above,
            bar_side: None,
            bar_drag: None,
            shaped: None,
            minimized: false,
            visual_check: script.is_some(),
            script,
        })
    }

    pub fn context(&self) -> egui::Context {
        self.context.clone()
    }

    /// 시각 검수를 마치고 임시 녹화를 지운 뒤 앱을 닫는다.
    pub fn discard_and_close(&mut self) {
        match std::mem::replace(&mut self.mode, Mode::Ready) {
            Mode::Edit(editor) | Mode::Save(_, editor) => editor.discard(),
            Mode::Recording(recorder, dir) => {
                drop(recorder.stop());
                let _ = std::fs::remove_dir_all(dir);
            }
            mode => self.mode = mode,
        }
        self.send(ViewportCommand::Close);
    }

    pub fn session(&mut self) -> Option<&mut SaveSession> {
        match &mut self.mode {
            Mode::Save(session, _) => Some(session),
            _ => None,
        }
    }

    pub fn editor(&self) -> Option<&EditSession> {
        match &self.mode {
            Mode::Edit(editor) => Some(editor),
            _ => None,
        }
    }

    pub fn hwnd(&self) -> Option<isize> {
        self.hwnd
    }

    pub fn frame_hwnd(&self) -> isize {
        self.frame.hwnd()
    }

    /// 지금 녹화할 곳.
    pub fn region(&self) -> Rect {
        self.region
    }

    pub fn is_picking(&self) -> bool {
        matches!(self.mode, Mode::Picking(_))
    }

    /// 녹화 중인 임시 프로젝트 폴더.
    pub fn recording_dir(&self) -> Option<&std::path::Path> {
        match &self.mode {
            Mode::Recording(_, dir) => Some(dir),
            _ => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match &self.bar.mode {
            BarMode::Error(message) => Some(message),
            _ => None,
        }
    }

    fn send(&self, command: ViewportCommand) {
        self.context.send_viewport_cmd(command);
    }

    fn exclude_window(&self, excluded: bool) {
        if let Some(hwnd) = self.hwnd
            && !self.visual_check
        {
            screen::set_capture_excluded(hwnd, excluded);
        }
    }

    fn set_target(&mut self, target: Target) {
        self.target = target;
        let region = match target {
            Target::Region(region) => {
                self.area = region;
                Some(region)
            }
            Target::Window(hwnd) => screen::window_rect(hwnd),
        };
        if let Some(region) = region {
            self.show_region(region);
        }
        self.bar.window_target = matches!(target, Target::Window(_));
        if self.bar.window_target {
            self.bar_side = None;
        }
        self.frame.set_target(target);
    }

    /// 실제 조건 측정과 시각 검수가 녹화할 곳을 정한다.
    pub fn use_target(&mut self, target: Target) {
        self.set_target(target);
    }

    fn show_region(&mut self, region: Rect) {
        self.region = region;
        self.bar.size_text = size_text(region);
    }

    fn start_pick(&mut self, mode: PickMode) {
        let (send, receive) = mpsc::channel();
        let context = self.context.clone();
        let style = theme::overlay_style();
        self.frame.set_visible(false);
        thread::spawn(move || {
            let _ = send.send(overlay::pick(mode, style));
            context.request_repaint();
        });
        self.mode = Mode::Picking(receive);
    }

    fn poll_pick(&mut self) {
        let Mode::Picking(receive) = &self.mode else {
            return;
        };
        let result = match receive.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("고르기가 중단됐습니다")),
        };
        self.mode = Mode::Ready;
        let mut focus = if self.bar.window_target {
            BarFocus::Window
        } else {
            BarFocus::Region
        };
        match result {
            Ok(Picked::Region(region)) => {
                self.set_target(Target::Region(region));
                focus = BarFocus::Region;
            }
            Ok(Picked::Window(window)) => {
                self.set_target(Target::Window(window));
                focus = BarFocus::Window;
            }
            Ok(Picked::Cancelled) => {}
            Err(error) => self.fail(format!("고르지 못했습니다: {error:#}")),
        }
        self.frame.set_visible(true);
        self.bar.focus = Some(focus);
        self.send(ViewportCommand::Focus);
    }

    fn fail(&mut self, message: String) {
        self.bar.mode = BarMode::Error(message);
        self.bar.focus = Some(BarFocus::Dismiss);
    }

    fn start_recording(&mut self) {
        let dir = std::env::temp_dir().join("QuickCam").join(format!(
            "{}-{}",
            screen::timestamp_name(),
            std::process::id()
        ));
        match Recorder::start(self.target, self.bar.fps, self.bar.audio, &dir) {
            Ok(recorder) => {
                self.frame.set_locked(true);
                self.mode = Mode::Recording(recorder, dir);
                self.bar.mode = BarMode::Recording {
                    elapsed: Duration::ZERO,
                    paused: false,
                };
            }
            Err(error) => {
                // 시작하지 못한 폴더에는 남길 것이 없다.
                let _ = std::fs::remove_dir_all(dir);
                self.fail(format!("녹화를 시작하지 못했습니다: {error:#}"));
            }
        }
    }

    fn stop_recording(&mut self) {
        let Mode::Recording(..) = &self.mode else {
            return;
        };
        let Mode::Recording(recorder, dir) = std::mem::replace(&mut self.mode, Mode::Ready) else {
            return;
        };
        self.frame.set_paused(false);
        self.frame.set_locked(false);
        self.bar.mode = BarMode::Ready;
        match recorder.stop() {
            Ok(recorded) => {
                self.frame.set_visible(false);
                let audio_missing = matches!(recorded.audio, AudioStatus::Unavailable(_));
                let editor =
                    EditSession::new(self.context.clone(), dir, recorded.project, audio_missing);
                self.mode = Mode::Edit(Box::new(editor));
                self.show_editor_window();
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(dir);
                self.fail(format!("녹화를 저장할 수 없습니다: {error:#}"));
            }
        }
    }

    pub fn bar_action(&mut self, action: BarAction) {
        match action {
            BarAction::PickRegion => self.start_pick(PickMode::Region),
            BarAction::PickWindow => self.start_pick(PickMode::Window),
            BarAction::SizeCommitted => {
                let parsed = self
                    .bar
                    .size_text
                    .each_ref()
                    .map(|t| t.trim().parse::<i32>());
                if let [Ok(width), Ok(height)] = parsed
                    && (width, height) != (self.region.width, self.region.height)
                    && let Ok(monitor) = screen::monitor_for(self.region)
                {
                    let region = Rect {
                        width,
                        height,
                        ..self.region
                    }
                    .clamped_into(monitor.rect);
                    self.set_target(Target::Region(region));
                } else {
                    self.bar.size_text = size_text(self.region);
                }
            }
            BarAction::Fps(_) | BarAction::Audio(_) => {}
            BarAction::Record => self.start_recording(),
            BarAction::Pause | BarAction::Resume => {
                if let Mode::Recording(recorder, _) = &self.mode {
                    let pause = action == BarAction::Pause;
                    if pause {
                        recorder.pause();
                    } else {
                        recorder.resume();
                    }
                    self.frame.set_paused(pause);
                }
            }
            BarAction::Stop => self.stop_recording(),
            BarAction::DismissError => {
                self.bar.mode = BarMode::Ready;
                self.bar.focus = Some(BarFocus::Record);
            }
            BarAction::Close => self.send(ViewportCommand::Close),
            BarAction::MoveStart { pressed } => self.start_bar_drag(pressed),
            BarAction::Move => self.drag_bar(),
            BarAction::MoveEnd => self.end_bar_drag(),
        }
    }

    /// 창의 닫기 단추와 Alt+F4.
    fn handle_close_request(&mut self) {
        let requested = self
            .context
            .input(|input| input.viewport().close_requested());
        if !requested || self.script.as_ref().is_some_and(|script| script.finished()) {
            return;
        }
        match &mut self.mode {
            Mode::Ready | Mode::Picking(_) => {}
            Mode::Recording(..) => {
                self.send(ViewportCommand::CancelClose);
                self.stop_recording();
            }
            Mode::Edit(editor) => {
                let request = editor.request_close();
                self.send(ViewportCommand::CancelClose);
                self.context.request_repaint();
                if let Some(request) = request {
                    self.edit_request(request);
                }
            }
            Mode::Save(..) => {
                self.send(ViewportCommand::CancelClose);
                self.request_close_save();
            }
        }
    }

    fn poll(&mut self) {
        self.poll_pick();
        while let Ok(event) = self.frame_events.try_recv() {
            match event {
                FrameEvent::Changed(region) => {
                    if matches!(self.target, Target::Region(_)) {
                        self.target = Target::Region(region);
                        self.area = region;
                    }
                    self.show_region(region);
                }
                FrameEvent::TargetClosed => {
                    if matches!(self.mode, Mode::Recording(..)) {
                        self.stop_recording();
                    }
                    self.set_target(Target::Region(self.area));
                }
            }
        }
        if let Mode::Recording(recorder, _) = &self.mode {
            if recorder.is_broken() {
                self.stop_recording();
            } else {
                self.bar.mode = BarMode::Recording {
                    elapsed: recorder.elapsed(),
                    paused: recorder.is_paused(),
                };
                self.context
                    .request_repaint_after(Duration::from_millis(100));
            }
        }
        if let Mode::Save(session, _) = &mut self.mode {
            session.poll();
        }
    }
}

fn size_text(region: Rect) -> [String; 2] {
    [region.width.to_string(), region.height.to_string()]
}

impl eframe::App for QuickCam {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::BACKGROUND.to_normalized_gamma_f32()
    }

    /// 창이 최소화돼 그리지 않을 때도 불린다.
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
        self.handle_close_request();
        self.follow_minimize();
        self.poll();
        if let Some(mut script) = self.script.take() {
            script.advance(self);
            self.script = Some(script);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut eframe::Frame) {
        if self.hwnd.is_none()
            && let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            self.hwnd = Some(handle.hwnd.get());
            self.exclude_window(true);
        }
        match &mut self.mode {
            Mode::Edit(editor) => {
                let request = editor.ui(ui);
                self.center_window(self.editor_size());
                if let Some(request) = request {
                    self.edit_request(request);
                }
            }
            Mode::Save(session, _) => {
                let (height, actions) = save_view::show(ui, &mut session.model);
                let size = egui::vec2(theme::SAVE_WIDTH, height);
                self.fit(size);
                self.center_window(size);
                for action in actions {
                    self.save_action(action, window);
                }
            }
            _ => self.show_bar(ui),
        }
    }
}
