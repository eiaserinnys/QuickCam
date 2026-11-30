//! 창 모양, 크기, 자리. 막대는 녹화할 곳을 따라다니고 편집기와 저장 창은 가운데에 뜬다.

use anyhow::Result;
use egui::{ViewportCommand, WindowLevel};
use quickcam_win::{Rect, screen};

use super::{Mode, QuickCam};
use crate::theme;

const DEFAULT_SIZE: (i32, i32) = (960, 540);

pub(super) fn initial_region() -> Result<Rect> {
    let monitor = screen::primary_monitor()?;
    let work = monitor.work;
    let width = DEFAULT_SIZE.0.min(work.width * 3 / 4);
    let height = DEFAULT_SIZE.1.min(work.height * 3 / 5);
    Ok(Rect {
        x: work.x + (work.width - width) / 2,
        y: work.y + (work.height - height) / 2,
        width,
        height,
    })
}

impl QuickCam {
    pub(super) fn follow_minimize(&mut self) {
        let minimized = self
            .context
            .input(|input| input.viewport().minimized == Some(true));
        if minimized != self.minimized {
            self.minimized = minimized;
            if !matches!(self.mode, Mode::Edit(_) | Mode::Save(..) | Mode::Picking(_)) {
                self.frame.set_visible(!minimized);
            }
        }
    }

    /// 창 크기를 내용에 맞춘다.
    pub(super) fn fit(&self, size: egui::Vec2) {
        let current = self
            .context
            .input(|input| input.viewport().inner_rect.map(|rect| rect.size()));
        if current.is_none_or(|current| (current - size).abs().max_elem() > 0.5) {
            self.send(ViewportCommand::InnerSize(size));
        }
    }

    /// 막대 창을 틀의 곡률로 자른다.
    pub(super) fn round_bar(&mut self) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let size = screen::window_size(hwnd);
        if self.shaped != size {
            self.shaped = size;
            let radius = f32::from(theme::RADIUS) * self.context.pixels_per_point();
            screen::shape_window(hwnd, Some(radius.round() as i32));
        }
    }

    /// 막대는 틀 위에, 자리가 없으면 아래나 안쪽에 둔다.
    pub(super) fn place_bar(&mut self, size: egui::Vec2) {
        let (Some(hwnd), Ok(monitor)) = (self.hwnd, screen::monitor_for(self.region)) else {
            return;
        };
        let scale = self.context.pixels_per_point();
        let (width, height) = ((size.x * scale) as i32, (size.y * scale) as i32);
        let frame = (theme::frame_style().thickness as f32 * monitor.scale) as i32;
        let gap = frame + (theme::BAR_GAP * monitor.scale) as i32;
        let work = monitor.work;
        let x = (self.region.x - frame)
            .min(work.right() - width)
            .max(work.x);
        let mut y = self.region.y - gap - height;
        if y < work.y {
            y = self.region.bottom() + gap;
            if y + height > work.bottom() {
                y = self.region.y.max(work.y) + gap;
            }
        }
        if self.placed != Some((x, y)) {
            self.placed = Some((x, y));
            screen::move_window(hwnd, x, y);
        }
    }

    /// 처음 편집기 크기. 작업 영역에 맞추되 가장 작은 크기보다 작아지지 않는다.
    pub(super) fn editor_size(&self) -> egui::Vec2 {
        let Ok(monitor) = screen::monitor_for(self.region) else {
            return theme::EDITOR_SIZE;
        };
        let work = egui::vec2(monitor.work.width as f32, monitor.work.height as f32);
        let share = work * (theme::EDITOR_WORK_SHARE / monitor.scale);
        share.min(theme::EDITOR_SIZE).max(theme::EDITOR_MIN_SIZE)
    }

    pub(super) fn show_editor_window(&mut self) {
        self.show_titled_window("퀵캠 편집");
        self.send(ViewportCommand::Resizable(true));
        self.enable_maximize(true);
        self.send(ViewportCommand::MinInnerSize(theme::EDITOR_MIN_SIZE));
        self.send(ViewportCommand::InnerSize(self.editor_size()));
    }

    pub(super) fn show_save_window(&mut self) {
        self.fix_window_size();
        self.show_titled_window("퀵캠 저장");
    }

    pub(super) fn show_bar_window(&mut self) {
        self.fix_window_size();
        self.send(ViewportCommand::Decorations(false));
        self.send(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        self.send(ViewportCommand::Title("퀵캠".into()));
        self.placed = None;
    }

    fn show_titled_window(&mut self, title: &str) {
        self.exclude_window(false);
        self.send(ViewportCommand::Decorations(true));
        self.send(ViewportCommand::WindowLevel(WindowLevel::Normal));
        self.send(ViewportCommand::Title(title.into()));
        self.send(ViewportCommand::Focus);
        self.placed = None;
        self.shaped = None;
        if let Some(hwnd) = self.hwnd {
            screen::shape_window(hwnd, None);
        }
    }

    /// 편집기에서 키운 창을 내용에 맞추는 고정 창으로 되돌린다.
    fn fix_window_size(&self) {
        self.send(ViewportCommand::Maximized(false));
        self.send(ViewportCommand::Resizable(false));
        self.enable_maximize(false);
        self.send(ViewportCommand::MinInnerSize(egui::Vec2::ZERO));
    }

    fn enable_maximize(&self, maximize: bool) {
        self.send(ViewportCommand::EnableButtons {
            close: true,
            minimized: true,
            maximize,
        });
    }

    pub(super) fn center_window(&mut self, size: egui::Vec2) {
        let (Some(hwnd), Ok(monitor)) = (self.hwnd, screen::monitor_for(self.region)) else {
            return;
        };
        if self.placed.is_some() {
            return;
        }
        let scale = self.context.pixels_per_point();
        let (width, height) = ((size.x * scale) as i32, (size.y * scale) as i32);
        let title = (theme::CONTROL * scale) as i32;
        let x = monitor.work.x + (monitor.work.width - width) / 2;
        let y = monitor.work.y + (monitor.work.height - height - title).max(0) / 2;
        self.placed = Some((x, y));
        screen::move_window(hwnd, x, y);
    }
}
