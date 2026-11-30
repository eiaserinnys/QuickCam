//! 창 모양, 크기, 자리. 막대는 녹화할 곳을 따라다니고 편집기와 저장 창은 가운데에 뜬다.

use anyhow::Result;
use egui::{ViewportCommand, WindowLevel};
use quickcam_win::{Rect, Target, screen};

use super::{Mode, QuickCam};
use crate::bar::{self, BarAction};
use crate::theme;

const DEFAULT_SIZE: (i32, i32) = (960, 540);

/// 녹화할 곳에서 막대가 놓이는 쪽.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BarSide {
    Above,
    Below,
    Inside,
}

/// 막대를 끌기 시작한 때의 커서, 녹화할 곳, 막대가 있던 쪽.
#[derive(Clone, Copy)]
pub(super) struct BarDrag {
    cursor: (i32, i32),
    region: Rect,
    side: BarSide,
}

/// 막대 창과 틀 사이의 물리 화소 길이.
struct BarMetrics {
    width: i32,
    height: i32,
    frame: i32,
    gap: i32,
}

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
    /// 막대를 그리고, 창을 막대에 맞춰 놓고, 막대에서 한 일을 한다.
    pub(super) fn show_bar(&mut self, ui: &mut egui::Ui) {
        self.bar.movable =
            matches!(self.mode, Mode::Ready) && matches!(self.target, Target::Region(_));
        if !self.bar.movable {
            self.bar_drag = None;
        }
        let (size, actions) = bar::show(ui, &mut self.bar);
        self.bar_size = size;
        self.fit(size);
        // 끌기는 막대를 놓기 전에 처리해 틀과 막대가 같은 그림에서 움직인다.
        let (moves, others): (Vec<_>, Vec<_>) = actions.into_iter().partition(|action| {
            matches!(
                action,
                BarAction::MoveStart { .. } | BarAction::Move | BarAction::MoveEnd
            )
        });
        for action in moves {
            self.bar_action(action);
        }
        self.place_bar();
        self.round_bar();
        for action in others {
            self.bar_action(action);
        }
    }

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
    fn round_bar(&mut self) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let size = screen::window_size(hwnd);
        if self.shaped != size {
            self.shaped = size;
            let radius = theme::BAR_RADIUS * self.context.pixels_per_point();
            screen::shape_window(hwnd, Some(radius.round() as i32));
        }
    }

    fn bar_metrics(&self, monitor: &screen::Monitor) -> BarMetrics {
        let scale = self.context.pixels_per_point();
        let frame = (theme::frame_style().thickness as f32 * monitor.scale) as i32;
        BarMetrics {
            width: (self.bar_size.x * scale) as i32,
            height: (self.bar_size.y * scale) as i32,
            frame,
            gap: frame + (theme::BAR_GAP * monitor.scale) as i32,
        }
    }

    /// 막대는 틀 위에, 자리가 없으면 아래나 안쪽에 둔다. 끌어 옮긴 쪽은 자리가 있는 동안 지킨다.
    fn place_bar(&mut self) {
        let (Some(hwnd), Ok(monitor)) = (self.hwnd, screen::monitor_for(self.region)) else {
            return;
        };
        let BarMetrics {
            width,
            height,
            frame,
            gap,
        } = self.bar_metrics(&monitor);
        let work = monitor.work;
        let x = (self.region.x - frame)
            .min(work.right() - width)
            .max(work.x);
        let above = self.region.y - gap - height;
        let below = self.region.bottom() + gap;
        let fits = |side| match side {
            BarSide::Above => above >= work.y,
            BarSide::Below => below + height <= work.bottom(),
            BarSide::Inside => false,
        };
        self.side = match (self.bar_drag, self.bar_side) {
            (Some(drag), _) => drag.side,
            (None, Some(side)) if fits(side) => side,
            _ => {
                self.bar_side = None;
                [BarSide::Above, BarSide::Below]
                    .into_iter()
                    .find(|&side| fits(side))
                    .unwrap_or(BarSide::Inside)
            }
        };
        let y = match self.side {
            BarSide::Above => above,
            BarSide::Below => below,
            BarSide::Inside => self.region.y.max(work.y) + gap,
        };
        if self.placed != Some((x, y)) {
            self.placed = Some((x, y));
            screen::move_window(hwnd, x, y);
        }
    }

    pub(super) fn start_bar_drag(&mut self, pressed: egui::Pos2) {
        let Some((x, y)) = self.hwnd.and_then(screen::client_origin) else {
            return;
        };
        // 끌기 전에는 창이 움직이지 않았다. 지금 커서는 이 입력보다 앞서 있을 수 있어 쓰지 않는다.
        let pressed = (pressed.to_vec2() * self.context.pixels_per_point()).round();
        self.bar_drag = Some(BarDrag {
            cursor: (x + pressed.x as i32, y + pressed.y as i32),
            region: self.region,
            side: self.side,
        });
    }

    /// 녹화할 곳을 커서가 움직인 만큼 옮긴다. 막대는 `place_bar`가 따라 옮긴다.
    pub(super) fn drag_bar(&mut self) {
        let Some(drag) = self.bar_drag else {
            return;
        };
        let (x, y) = screen::cursor_position();
        let moved = Rect {
            x: drag.region.x + x - drag.cursor.0,
            y: drag.region.y + y - drag.cursor.1,
            ..drag.region
        };
        // 어느 화면에도 걸치지 않게 멀리 끌면 지금 있는 모니터에 남긴다. 주 모니터로 튀지 않는다.
        let on_screen = screen::monitors()
            .iter()
            .any(|monitor| monitor.rect.overlap(moved) > 0);
        let Ok(monitor) = screen::monitor_for(if on_screen { moved } else { self.region }) else {
            return;
        };
        let mut region = moved.clamped_into(monitor.rect);
        // 막대가 있던 쪽에서 작업 영역 밖으로 나가지 않게 묶는다.
        let BarMetrics { height, gap, .. } = self.bar_metrics(&monitor);
        let work = monitor.work;
        match drag.side {
            BarSide::Above => region.y = region.y.max(work.y + gap + height),
            BarSide::Below => region.y = region.y.min(work.bottom() - gap - height - region.height),
            BarSide::Inside => {}
        }
        if region != self.region {
            self.set_target(Target::Region(region));
        }
        self.context.request_repaint();
    }

    pub(super) fn end_bar_drag(&mut self) {
        if let Some(drag) = self.bar_drag.take()
            && drag.side != BarSide::Inside
        {
            self.bar_side = Some(drag.side);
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
