//! 녹화를 마친 뒤의 저장 창. 그리기만 하고 동작은 앱이 한다.

use egui::{
    CornerRadius, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use quickcam_core::Quality;

use crate::theme;
use crate::widgets::{self, Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Stage {
    Ready,
    Saving(f32),
    Saved(String),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SaveFocus {
    Save,
    OpenFolder,
    Retry,
    Keep,
}

pub struct SaveModel {
    pub stage: Stage,
    pub format: Format,
    pub quality: Quality,
    pub estimate: Option<u64>,
    pub summary: String,
    /// PC 소리를 켰는데 담기지 않았다.
    pub audio_missing: bool,
    pub preview: Option<egui::TextureHandle>,
    pub confirm_discard: bool,
    pub focus: Option<SaveFocus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAction {
    Format(Format),
    Quality(Quality),
    Save,
    OpenFolder,
    Edit,
    Close,
    Discard,
    Keep,
}

pub fn size_text(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("약 {} KB", bytes.div_ceil(1000))
    } else {
        format!("약 {:.1} MB", bytes as f64 / 1_000_000.0)
    }
}

/// 저장 창을 그리고 그 높이와 사용자가 한 일을 돌려준다.
pub fn show(ui: &mut Ui, model: &mut SaveModel) -> (f32, Vec<SaveAction>) {
    let mut actions = Vec::new();
    let focus = model.focus.take();
    let space = egui::Rect::from_min_size(ui.max_rect().min, vec2(theme::SAVE_WIDTH, 4096.0));
    let response = ui.scope_builder(egui::UiBuilder::new().max_rect(space), |ui| {
        Frame::new()
            .fill(theme::BACKGROUND)
            .inner_margin(Margin::same(theme::DIALOG_PADDING as i8))
            .show(ui, |ui| {
                let width = theme::SAVE_WIDTH - 2.0 * theme::DIALOG_PADDING;
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = theme::SPACE_2;
                preview(ui, model, width);
                summary(ui, model, width, &mut actions);
                ui.add_space(theme::SPACE_2);
                let idle = !matches!(model.stage, Stage::Saving(_)) && !model.confirm_discard;
                ui.add_enabled_ui(idle, |ui| choices(ui, model, &mut actions));
                ui.add_space(theme::SPACE_2);
                footer(ui, model, focus, width, &mut actions);
            })
            .response
    });
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        if model.confirm_discard {
            actions.push(SaveAction::Keep);
        } else if !matches!(model.stage, Stage::Saving(_)) {
            actions.push(SaveAction::Close);
        }
    }
    (response.inner.rect.height(), actions)
}

fn summary(ui: &mut Ui, model: &SaveModel, width: f32, actions: &mut Vec<SaveAction>) {
    let part = |color| egui::TextFormat::simple(theme::font(theme::META), color);
    let mut line = egui::text::LayoutJob::default();
    line.append(&model.summary, 0.0, part(theme::MUTED));
    if model.audio_missing && model.format == Format::Mp4 {
        line.append(" · ", 0.0, part(theme::MUTED));
        line.append("PC 소리 없음", 0.0, part(theme::ACCENT));
    }
    ui.allocate_ui_with_layout(
        vec2(width, theme::CONTROL),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(line);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let idle = !matches!(model.stage, Stage::Saving(_)) && !model.confirm_discard;
                ui.add_enabled_ui(idle, |ui| {
                    if widgets::button(ui, "편집", Kind::Secondary, None, None).clicked() {
                        actions.push(SaveAction::Edit);
                    }
                });
            });
        },
    );
}

fn preview(ui: &mut Ui, model: &SaveModel, width: f32) {
    let (area, _) = ui.allocate_exact_size(vec2(width, theme::PREVIEW_HEIGHT), Sense::hover());
    let radius = CornerRadius::same(theme::RADIUS_INNER);
    ui.painter().rect_filled(area, radius, theme::SURFACE);
    if let Some(texture) = &model.preview {
        let room = area.shrink(theme::PREVIEW_INSET);
        let size = texture.size_vec2();
        let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
        let image = Rect::from_center_size(room.center(), size * scale);
        egui::Image::new(texture).paint_at(ui, image);
    }
    ui.painter().rect_stroke(
        area,
        radius,
        Stroke::new(theme::BORDER_WIDTH, theme::BORDER),
        StrokeKind::Inside,
    );
}

fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (area, _) = ui.allocate_exact_size(
            vec2(theme::SAVE_LABEL_WIDTH, theme::CONTROL),
            Sense::hover(),
        );
        ui.painter().text(
            area.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            theme::font(theme::BODY),
            theme::MUTED,
        );
        content(ui);
    });
}

fn choices(ui: &mut Ui, model: &mut SaveModel, actions: &mut Vec<SaveAction>) {
    row(ui, "형식", |ui| {
        let selected = usize::from(model.format == Format::Gif);
        let responses = widgets::segmented(ui, &["MP4", "GIF"], Some(selected));
        for (response, format) in responses.iter().zip([Format::Mp4, Format::Gif]) {
            if response.clicked() && model.format != format {
                model.format = format;
                actions.push(SaveAction::Format(format));
            }
        }
    });
    row(ui, "화질", |ui| {
        let qualities = [Quality::High, Quality::Medium, Quality::Low];
        let selected = qualities.iter().position(|&q| q == model.quality);
        let responses = widgets::segmented(ui, &["높음", "보통", "낮음"], selected);
        for (response, quality) in responses.iter().zip(qualities) {
            if response.clicked() && model.quality != quality {
                model.quality = quality;
                actions.push(SaveAction::Quality(quality));
            }
        }
    });
    row(ui, "예상 크기", |ui| {
        let text = model.estimate.map_or_else(|| "계산 중".into(), size_text);
        ui.label(egui::RichText::new(text).font(theme::bold(theme::BODY)));
    });
}

/// 상태 줄과 단추 줄. 어느 단계에서도 자리가 같다.
fn footer(
    ui: &mut Ui,
    model: &SaveModel,
    focus: Option<SaveFocus>,
    width: f32,
    actions: &mut Vec<SaveAction>,
) {
    let (area, _) = ui.allocate_exact_size(vec2(width, theme::SAVE_FOOTER_HEIGHT), Sense::hover());
    let status = Rect::from_min_size(area.min, vec2(width, theme::SAVE_STATUS_HEIGHT));
    let buttons = Rect::from_min_size(
        pos2(area.left(), status.bottom() + theme::SPACE_2),
        vec2(width, theme::CONTROL),
    );
    let line = |ui: &mut Ui, rect: Rect| {
        ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        )
    };
    // 단추를 먼저 만들어야 Tab이 결과의 파일 이름보다 단추에 먼저 닿는다.
    button_row(&mut line(ui, buttons), model, focus, width, actions);
    status_line(&mut line(ui, status), model);
}

fn button_row(
    ui: &mut Ui,
    model: &SaveModel,
    focus: Option<SaveFocus>,
    width: f32,
    actions: &mut Vec<SaveAction>,
) {
    let half = (width - theme::SPACE_2) / 2.0;
    let pair = |ui: &mut Ui,
                first: (&str, SaveAction, Option<SaveFocus>),
                second: (&str, SaveAction, Option<SaveFocus>),
                actions: &mut Vec<SaveAction>| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        for ((label, action, wanted), kind) in [(first, Kind::Primary), (second, Kind::Secondary)] {
            let response = widgets::button(ui, label, kind, None, Some(half));
            if wanted.is_some() && focus == wanted {
                response.request_focus();
            }
            if response.clicked() {
                actions.push(action);
            }
        }
    };

    if model.confirm_discard {
        pair(
            ui,
            ("돌아가기", SaveAction::Keep, Some(SaveFocus::Keep)),
            ("버리기", SaveAction::Discard, None),
            actions,
        );
        return;
    }
    match &model.stage {
        Stage::Ready => {
            let save = widgets::button(ui, "저장", Kind::Primary, None, Some(width));
            if focus == Some(SaveFocus::Save) {
                save.request_focus();
            }
            if save.clicked() {
                actions.push(SaveAction::Save);
            }
        }
        Stage::Saving(progress) => {
            let bar =
                Rect::from_center_size(ui.max_rect().center(), vec2(width, theme::PROGRESS_HEIGHT));
            let radius = theme::pill(bar.height());
            ui.painter().rect_filled(bar, radius, theme::SURFACE);
            let mut done = bar;
            done.set_width((width * progress.clamp(0.0, 1.0)).max(bar.height()));
            ui.painter().rect_filled(done, radius, theme::ACCENT);
        }
        Stage::Saved(_) => pair(
            ui,
            (
                "폴더 열기",
                SaveAction::OpenFolder,
                Some(SaveFocus::OpenFolder),
            ),
            ("닫기", SaveAction::Close, None),
            actions,
        ),
        Stage::Failed(_) => pair(
            ui,
            ("다시 시도", SaveAction::Save, Some(SaveFocus::Retry)),
            ("닫기", SaveAction::Close, None),
            actions,
        ),
    }
}

/// 상태와 그 대상을 한 줄에 둔다.
fn status_line(ui: &mut Ui, model: &SaveModel) {
    let strong = |ui: &mut Ui, text: &str, color: egui::Color32| {
        ui.label(
            egui::RichText::new(text)
                .font(theme::bold(theme::BODY))
                .color(color),
        );
    };
    let result = |ui: &mut Ui, state: &str, color: egui::Color32, detail: &str| {
        strong(ui, state, color);
        ui.add(
            egui::Label::new(
                egui::RichText::new(detail)
                    .size(theme::META)
                    .color(theme::MUTED),
            )
            .selectable(true)
            .truncate(),
        );
    };

    if model.confirm_discard {
        strong(ui, "저장하지 않고 버릴까요?", theme::TEXT);
        return;
    }
    match &model.stage {
        Stage::Ready => {}
        Stage::Saving(progress) => {
            let text = format!("저장 중 {:.0}%", progress * 100.0);
            let font = theme::bold(theme::BODY);
            let width = widgets::tabular_width(ui, &text, &font);
            let (area, response) =
                ui.allocate_exact_size(vec2(width, theme::SAVE_STATUS_HEIGHT), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
            widgets::paint_tabular(
                ui,
                area.left_center(),
                &text,
                &font,
                theme::TEXT,
                ui.text_valign(),
            );
        }
        Stage::Saved(name) => result(ui, "저장했습니다", theme::TEXT, name),
        Stage::Failed(reason) => result(ui, "저장하지 못했습니다", theme::ACCENT, reason),
    }
}
