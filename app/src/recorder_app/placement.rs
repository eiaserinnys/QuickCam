//! 창 크기와 자리. 막대는 녹화할 곳을 따라다니고 저장 창은 가운데에 뜬다.

use anyhow::Result;
use egui::ViewportCommand;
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
            if !matches!(self.mode, Mode::Save(_) | Mode::Picking(_)) {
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

    pub(super) fn center_save_window(&mut self, size: egui::Vec2) {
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
