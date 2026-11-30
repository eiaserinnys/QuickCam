//! 녹화 틀 위의 조작 막대. 그리기만 하고 동작은 앱이 한다.

use std::time::Duration;

use egui::{CornerRadius, Frame, Margin, Sense, Stroke, Ui, vec2};

use crate::theme;
use crate::widgets::{self, Icon, Kind};

pub const FPS_CHOICES: [u32; 5] = [10, 15, 20, 30, 60];
const ERROR_WIDTH: f32 = 360.0;

#[derive(Clone, PartialEq, Eq)]
pub enum BarMode {
    Ready,
    Recording { elapsed: Duration, paused: bool },
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BarFocus {
    Region,
    Window,
    Record,
    Dismiss,
}

pub struct BarModel {
    pub mode: BarMode,
    pub window_target: bool,
    pub size_text: [String; 2],
    pub fps: u32,
    pub audio: bool,
    /// 다음에 그릴 때 초점을 줄 곳.
    pub focus: Option<BarFocus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    PickRegion,
    PickWindow,
    SizeCommitted,
    Fps(u32),
    Audio(bool),
    Record,
    Pause,
    Resume,
    Stop,
    DismissError,
    Close,
}

pub fn clock_text(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub fn tenths_text(us: u64) -> String {
    let tenths = us / 100_000;
    format!(
        "{:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

/// 막대를 그리고 그 크기와 사용자가 한 일을 돌려준다.
pub fn show(ui: &mut Ui, model: &mut BarModel) -> (egui::Vec2, Vec<BarAction>) {
    let mut actions = Vec::new();
    let focus = model.focus.take();
    // 창이 아직 좁아도 막대는 제 폭대로 놓인다.
    let space = egui::Rect::from_min_size(ui.max_rect().min, vec2(4096.0, theme::BAR_HEIGHT * 2.0));
    let response = ui.scope_builder(egui::UiBuilder::new().max_rect(space), |ui| {
        Frame::new()
            .fill(theme::BACKGROUND)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS))
            .inner_margin(Margin::same(theme::SPACE_3 as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(theme::CONTROL);
                    ui.spacing_mut().item_spacing.x = theme::SPACE_1;
                    match model.mode.clone() {
                        BarMode::Ready => ready(ui, model, focus, &mut actions),
                        BarMode::Recording { elapsed, paused } => {
                            recording(ui, elapsed, paused, &mut actions);
                        }
                        BarMode::Error(message) => error(ui, &message, focus, &mut actions),
                    }
                });
            })
            .response
    });
    (response.inner.rect.size(), actions)
}

fn ready(ui: &mut Ui, model: &mut BarModel, focus: Option<BarFocus>, actions: &mut Vec<BarAction>) {
    let target = widgets::segmented(ui, &["영역", "창"], Some(usize::from(model.window_target)));
    for (response, action, wanted) in [
        (&target[0], BarAction::PickRegion, BarFocus::Region),
        (&target[1], BarAction::PickWindow, BarFocus::Window),
    ] {
        if focus == Some(wanted) {
            response.request_focus();
        }
        if response.clicked() {
            actions.push(action);
        }
    }
    ui.add_space(theme::SPACE_2);
    // 창 녹화의 크기는 창이 정한다.
    ui.add_enabled_ui(!model.window_target, |ui| {
        let [width, height] = &mut model.size_text;
        let first = widgets::number_field(ui, "가로", width);
        widgets::muted(ui, "×");
        let second = widgets::number_field(ui, "세로", height);
        if first.lost_focus() || second.lost_focus() {
            actions.push(BarAction::SizeCommitted);
        }
    });
    ui.add_space(theme::SPACE_2);
    let labels = ["10", "15", "20", "30", "60"];
    let selected = FPS_CHOICES.iter().position(|&fps| fps == model.fps);
    for (response, fps) in widgets::segmented(ui, &labels, selected)
        .iter()
        .zip(FPS_CHOICES)
    {
        if response.clicked() {
            model.fps = fps;
            actions.push(BarAction::Fps(fps));
        }
    }
    widgets::muted(ui, "fps");
    ui.add_space(theme::SPACE_2);
    if widgets::toggle(ui, "PC 소리", model.audio).clicked() {
        model.audio = !model.audio;
        actions.push(BarAction::Audio(model.audio));
    }
    ui.add_space(theme::SPACE_2);
    let record = widgets::button(ui, "녹화", Kind::Primary, Some(Icon::Record), None);
    if focus == Some(BarFocus::Record) {
        record.request_focus();
    }
    if record.clicked() {
        actions.push(BarAction::Record);
    }
    if widgets::icon_button(ui, "닫기", Icon::Close).clicked() {
        actions.push(BarAction::Close);
    }
}

fn recording(ui: &mut Ui, elapsed: Duration, paused: bool, actions: &mut Vec<BarAction>) {
    let (dot, _) = ui.allocate_exact_size(vec2(theme::ICON, theme::CONTROL), Sense::hover());
    let color = if paused {
        theme::DISABLED
    } else {
        theme::ACCENT
    };
    ui.painter()
        .circle_filled(dot.center(), theme::ICON / 2.0, color);
    ui.add_space(theme::SPACE_1);
    let galley =
        ui.painter()
            .layout_no_wrap(clock_text(elapsed), theme::bold(theme::TITLE), theme::TEXT);
    // 숫자 폭이 달라도 단추가 움직이지 않게 자리를 고정한다.
    let (area, response) =
        ui.allocate_exact_size(vec2(theme::NUMBER_FIELD, theme::CONTROL), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "지난 시간"));
    ui.painter().galley(
        egui::pos2(area.left(), area.center().y - galley.size().y / 2.0),
        galley,
        theme::TEXT,
    );
    ui.add_space(theme::SPACE_2);
    let (label, icon, action) = if paused {
        ("계속", Icon::Play, BarAction::Resume)
    } else {
        ("일시정지", Icon::Pause, BarAction::Pause)
    };
    let width = theme::NUMBER_FIELD * 2.0;
    // 두 상태가 같은 자리의 같은 단추라 초점이 그대로 남는다.
    if widgets::button(ui, label, Kind::Secondary, Some(icon), Some(width)).clicked() {
        actions.push(action);
    }
    if widgets::button(ui, "정지", Kind::Primary, Some(Icon::Stop), None).clicked() {
        actions.push(BarAction::Stop);
    }
}

fn error(ui: &mut Ui, message: &str, focus: Option<BarFocus>, actions: &mut Vec<BarAction>) {
    ui.add_space(theme::SPACE_2);
    ui.allocate_ui_with_layout(
        vec2(ERROR_WIDTH, theme::CONTROL),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(ERROR_WIDTH);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(message)
                        .color(theme::ACCENT)
                        .size(theme::BODY),
                )
                .selectable(true)
                .truncate(),
            );
        },
    );
    let dismiss = widgets::button(ui, "확인", Kind::Secondary, None, None);
    if focus == Some(BarFocus::Dismiss) {
        dismiss.request_focus();
    }
    if dismiss.clicked() || ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        actions.push(BarAction::DismissError);
    }
    if widgets::icon_button(ui, "닫기", Icon::Close).clicked() {
        actions.push(BarAction::Close);
    }
}
