//! 녹화 틀 위의 조작 막대. 그리기만 하고 동작은 앱이 한다.

use std::time::Duration;

use egui::{CornerRadius, CursorIcon, Frame, Margin, Response, Sense, Stroke, Ui, UiBuilder, vec2};

use crate::theme;
use crate::widgets::{self, Icon, Kind};

pub const FPS_CHOICES: [u32; 5] = [10, 15, 20, 30, 60];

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
    /// 막대를 끌어 녹화 틀과 함께 옮길 수 있다.
    pub movable: bool,
    /// 다음에 그릴 때 초점을 줄 곳.
    pub focus: Option<BarFocus>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// 막대를 끌기 시작했다. `travel`은 누른 자리에서 지금 포인터까지(창 기준 pt).
    MoveStart {
        travel: egui::Vec2,
    },
    Move,
    MoveEnd,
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
    // 막대 위에 있으면 이동 커서를 보이지 않는 단추와 칸.
    let mut controls = Vec::new();
    let focus = model.focus.take();
    // 창이 아직 좁아도 막대는 제 폭대로 놓인다.
    let space = egui::Rect::from_min_size(ui.max_rect().min, vec2(4096.0, theme::BAR_HEIGHT * 2.0));
    // 끌기만 감지하면 누르자마자 끌기가 된다. 누르기도 감지해야 6pt 안의 누름이 클릭으로 남는다.
    // Tab 순서에는 들지 않는다.
    let sense = if model.movable {
        Sense::CLICK | Sense::DRAG
    } else {
        Sense::hover()
    };
    let response = ui.scope_builder(UiBuilder::new().max_rect(space).sense(sense), |ui| {
        Frame::new()
            .fill(theme::BACKGROUND)
            .stroke(Stroke::new(theme::BORDER_WIDTH, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::BAR_RADIUS as u8))
            .inner_margin(Margin::same(theme::BAR_PADDING as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(theme::CONTROL);
                    // 간격은 요소 사이마다 하나씩 둔다.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    match model.mode.clone() {
                        BarMode::Ready => ready(ui, model, focus, &mut actions, &mut controls),
                        BarMode::Recording { elapsed, paused } => {
                            recording(ui, elapsed, paused, &mut actions);
                        }
                        BarMode::Error(message) => {
                            error(ui, &message, focus, &mut actions, &mut controls);
                        }
                    }
                });
            })
            .response
    });
    if model.movable {
        drag(ui, &response.response, &controls, &mut actions);
    }
    (response.inner.rect.size(), actions)
}

fn drag(ui: &Ui, background: &Response, controls: &[Response], actions: &mut Vec<BarAction>) {
    if background.drag_started() {
        let travel = ui.input(|input| {
            let pointer = &input.pointer;
            pointer
                .interact_pos()
                .zip(pointer.press_origin())
                .map(|(now, pressed)| now - pressed)
        });
        actions.push(BarAction::MoveStart {
            travel: travel.unwrap_or_default(),
        });
    }
    // 놓는 그림에서도 옮겨야 마지막 움직임이 빠지지 않는다.
    if background.dragged() || background.drag_stopped() {
        actions.push(BarAction::Move);
    }
    if background.drag_stopped() {
        actions.push(BarAction::MoveEnd);
    }
    // 숫자 칸의 글을 고르며 밖으로 나가도 이동 커서로 바꾸지 않는다.
    let over_empty = background.contains_pointer()
        && ui.ctx().dragged_id().is_none_or(|id| id == background.id)
        && !controls.iter().any(Response::contains_pointer);
    if background.dragged() || over_empty {
        ui.ctx().set_cursor_icon(CursorIcon::Move);
    }
}

fn ready(
    ui: &mut Ui,
    model: &mut BarModel,
    focus: Option<BarFocus>,
    actions: &mut Vec<BarAction>,
    controls: &mut Vec<Response>,
) {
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
    controls.extend(target);
    ui.add_space(theme::BAR_GROUP_GAP);
    // 창 녹화의 크기는 창이 정한다.
    ui.add_enabled_ui(!model.window_target, |ui| {
        let [width, height] = &mut model.size_text;
        let first = widgets::number_field(ui, "가로", width);
        ui.add_space(theme::UNIT_GAP);
        widgets::muted(ui, "×");
        ui.add_space(theme::UNIT_GAP);
        let second = widgets::number_field(ui, "세로", height);
        if first.lost_focus() || second.lost_focus() {
            actions.push(BarAction::SizeCommitted);
        }
        controls.extend([first, second]);
    });
    ui.add_space(theme::BAR_GROUP_GAP);
    let labels = ["10", "15", "20", "30", "60"];
    let selected = FPS_CHOICES.iter().position(|&fps| fps == model.fps);
    let choices = widgets::segmented(ui, &labels, selected);
    for (response, fps) in choices.iter().zip(FPS_CHOICES) {
        if response.clicked() {
            model.fps = fps;
            actions.push(BarAction::Fps(fps));
        }
    }
    controls.extend(choices);
    ui.add_space(theme::UNIT_GAP);
    widgets::muted(ui, "fps");
    ui.add_space(theme::BAR_GROUP_GAP);
    let audio = widgets::toggle(ui, "PC 소리", model.audio);
    if audio.clicked() {
        model.audio = !model.audio;
        actions.push(BarAction::Audio(model.audio));
    }
    ui.add_space(theme::BAR_GROUP_GAP);
    let record = widgets::button(ui, "녹화", Kind::Primary, Some(Icon::Record), None);
    if focus == Some(BarFocus::Record) {
        record.request_focus();
    }
    if record.clicked() {
        actions.push(BarAction::Record);
    }
    ui.add_space(theme::SPACE_1);
    let close = widgets::icon_button(ui, "닫기", Icon::Close);
    if close.clicked() {
        actions.push(BarAction::Close);
    }
    controls.extend([audio, record, close]);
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
    ui.add_space(theme::ICON_TEXT_GAP);
    let time = clock_text(elapsed);
    let font = theme::bold(theme::TITLE);
    // 초가 바뀌어도 시계와 뒤 단추가 움직이지 않는다.
    let width =
        widgets::tabular_width(ui, "00:00", &font).max(widgets::tabular_width(ui, &time, &font));
    let (area, response) = ui.allocate_exact_size(vec2(width, theme::CONTROL), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "지난 시간"));
    widgets::paint_tabular(ui, area.left_center(), &time, &font, theme::TEXT);
    ui.add_space(theme::BAR_GROUP_GAP);
    let (label, icon, action) = if paused {
        ("계속", Icon::Play, BarAction::Resume)
    } else {
        ("일시정지", Icon::Pause, BarAction::Pause)
    };
    // 두 상태의 폭이 같아야 「정지」가 움직이지 않는다.
    let widest = ["일시정지", "계속"]
        .map(|text| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), theme::font(theme::BODY), theme::TEXT)
                .size()
                .x
        })
        .into_iter()
        .fold(0.0, f32::max);
    let width = theme::ICON + theme::ICON_TEXT_GAP + widest + 2.0 * theme::BUTTON_PADDING;
    // 두 상태가 같은 자리의 같은 단추라 초점이 그대로 남는다.
    if widgets::button(ui, label, Kind::Secondary, Some(icon), Some(width)).clicked() {
        actions.push(action);
    }
    ui.add_space(theme::SPACE_2);
    if widgets::button(ui, "정지", Kind::Primary, Some(Icon::Stop), None).clicked() {
        actions.push(BarAction::Stop);
    }
}

fn error(
    ui: &mut Ui,
    message: &str,
    focus: Option<BarFocus>,
    actions: &mut Vec<BarAction>,
    controls: &mut Vec<Response>,
) {
    ui.add_space(theme::SPACE_3);
    let text = ui.allocate_ui_with_layout(
        vec2(theme::ERROR_WIDTH, theme::CONTROL),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(theme::ERROR_WIDTH);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(message)
                        .color(theme::ACCENT)
                        .size(theme::BODY),
                )
                .selectable(true)
                .truncate(),
            )
        },
    );
    ui.add_space(theme::BAR_GROUP_GAP);
    let dismiss = widgets::button(ui, "확인", Kind::Secondary, None, None);
    if focus == Some(BarFocus::Dismiss) {
        dismiss.request_focus();
    }
    if dismiss.clicked() || ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        actions.push(BarAction::DismissError);
    }
    ui.add_space(theme::SPACE_1);
    let close = widgets::icon_button(ui, "닫기", Icon::Close);
    if close.clicked() {
        actions.push(BarAction::Close);
    }
    controls.extend([text.inner, dismiss, close]);
}
