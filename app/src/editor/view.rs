//! 편집기 화면: 위 도구줄, 왼쪽 프레임 목록, 가운데 미리보기와 재생 줄, 오른쪽 동작.
//! 그리고 누른 것만 돌려준다.

use egui::containers::scroll_area::ScrollSource;
use egui::{
    Align, Align2, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Modal, Pos2, Rect,
    Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use quickcam_core::project::Crop;

use super::{Command, EditSession, Focus, Pick};
use crate::bar::tenths_text;
use crate::theme;
use crate::widgets::{self, Icon, Kind, Transport};

pub(super) fn show(ui: &mut Ui, session: &mut EditSession) -> Vec<Command> {
    let mut commands = Vec::new();
    // 대화상자의 첫 그림은 크기만 재므로, 그때는 초점 요청을 다음 그림으로 넘긴다.
    let focus = session.focus.take();
    let full = ui.ctx().content_rect();
    let mut root = ui.new_child(UiBuilder::new().max_rect(full));
    root.set_clip_rect(full);
    root.painter().rect_filled(full, 0.0, theme::BACKGROUND);

    let toolbar_area = Rect::from_min_size(full.min, vec2(full.width(), theme::TOOLBAR_HEIGHT));
    let body = Rect::from_min_max(
        pos2(full.left() + theme::EDITOR_PADDING, toolbar_area.bottom()),
        full.max - vec2(theme::EDITOR_PADDING, theme::EDITOR_PADDING),
    );
    let list_area = Rect::from_min_size(body.min, vec2(theme::LIST_WIDTH, body.height()));
    let panel_area = Rect::from_min_max(
        pos2(body.right() - theme::PANEL_WIDTH, body.top()),
        body.max,
    );
    let center_area = Rect::from_min_max(
        pos2(list_area.right() + theme::EDITOR_PADDING, body.top()),
        pos2(panel_area.left() - theme::EDITOR_PADDING, body.bottom()),
    );

    area(
        &mut root,
        toolbar_area.shrink(theme::EDITOR_PADDING),
        Layout::left_to_right(Align::Center),
        |ui| toolbar(ui, session, focus, &mut commands),
    );
    area(&mut root, list_area, Layout::top_down(Align::Min), |ui| {
        list(ui, session, &mut commands);
    });
    area(&mut root, center_area, Layout::top_down(Align::Min), |ui| {
        center(ui, session, &mut commands);
    });
    area(&mut root, panel_area, Layout::top_down(Align::Min), |ui| {
        panel(ui, session, focus, &mut commands);
    });
    if session.confirm_discard {
        confirm(&root, session, focus, &mut commands);
    }
    commands
}

fn area(ui: &mut Ui, rect: Rect, layout: Layout, content: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), content);
}

/// 켜짐 여부를 정하고, 누르면 동작을 담는다. 원하는 초점이면 준다.
fn press(
    ui: &mut Ui,
    session: &EditSession,
    command: Command,
    wanted: Option<(Option<Focus>, Focus)>,
    commands: &mut Vec<Command>,
    widget: impl FnOnce(&mut Ui) -> Response,
) {
    let response = ui.add_enabled_ui(session.enabled(command), widget).inner;
    if wanted.is_some_and(|(focus, own)| focus == Some(own)) {
        response.request_focus();
    }
    if response.clicked() {
        commands.push(command);
    }
}

fn toolbar(ui: &mut Ui, session: &EditSession, focus: Option<Focus>, commands: &mut Vec<Command>) {
    ui.spacing_mut().item_spacing.x = theme::SPACE_1;
    for (label, icon, command) in [
        ("되돌리기", Icon::Undo, Command::Undo),
        ("다시 하기", Icon::Redo, Command::Redo),
    ] {
        press(ui, session, command, None, commands, |ui| {
            widgets::icon_button(ui, label, icon)
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_3;
        press(
            ui,
            session,
            Command::Save,
            Some((focus, Focus::Save)),
            commands,
            |ui| {
                widgets::button(
                    ui,
                    "저장",
                    Kind::Primary,
                    None,
                    Some(theme::SAVE_BUTTON_WIDTH),
                )
            },
        );
        let (width, height) = session.project.output_size();
        let summary = format!(
            "{width}×{height} · {}프레임 · {}",
            session.project.frames.len(),
            tenths_text(session.plan.total_us)
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(summary)
                    .size(theme::META)
                    .color(theme::MUTED),
            )
            .truncate(),
        );
    });
}

fn list(ui: &mut Ui, session: &mut EditSession, commands: &mut Vec<Command>) {
    ui.spacing_mut().item_spacing.y = theme::SPACE_1;
    ui.spacing_mut().scroll.dormant_handle_opacity = theme::SCROLL_DORMANT_OPACITY;
    ui.spacing_mut().scroll.handle_min_length = theme::CONTROL;
    // 손잡이가 고른 줄의 테두리에 겹치지 않게 자리를 둔다.
    ui.spacing_mut().scroll.floating_allocated_width = theme::SPACE_2;
    let count = session.project.frames.len();
    let height = ui.available_height();
    let mut scroll = ScrollArea::vertical()
        .id_salt("frames")
        .auto_shrink(false)
        .scroll_source(ScrollSource::SCROLL_BAR | ScrollSource::MOUSE_WHEEL);
    if std::mem::take(&mut session.scroll_to_cursor) {
        // 가장자리의 흐림에 걸리지 않게 그만큼 안으로 들인다.
        let margin = ui.spacing().scroll.fade.size;
        let top = session.cursor as f32 * (theme::ROW_HEIGHT + theme::SPACE_1);
        let bottom = top + theme::ROW_HEIGHT;
        if top - margin < session.list_offset {
            scroll = scroll.vertical_scroll_offset((top - margin).max(0.0));
        } else if bottom + margin > session.list_offset + height {
            scroll = scroll.vertical_scroll_offset(bottom + margin - height);
        }
    }
    let scale = ui.ctx().pixels_per_point();
    let fit = [theme::THUMB.x, theme::THUMB.y].map(|side| (side * scale).round() as usize);
    let (width, height) = session.project.output_size();
    let picture = vec2(width as f32, height as f32);
    let output = scroll.show_rows(ui, theme::ROW_HEIGHT, count, |ui, rows| {
        let mut missing = Vec::new();
        for index in rows {
            let key = session.picture_key(index);
            let thumb = session.pictures.thumb(&key);
            let response = widgets::frame_row(
                ui,
                thumb,
                picture,
                index + 1,
                session.project.frames[index].delay_ms,
                session.selected.contains(&index),
                session.cursor == index,
            );
            if thumb.is_none() {
                missing.push(key);
            }
            if response.clicked() {
                let modifiers = ui.input(|input| input.modifiers);
                let pick = if modifiers.shift {
                    Pick::Range
                } else if modifiers.command {
                    Pick::Toggle
                } else {
                    Pick::One
                };
                commands.push(Command::Select(index, pick));
            }
        }
        session.pictures.want_thumbs(missing, fit);
    });
    session.list_offset = output.state.clamped_offset().y;
}

fn center(ui: &mut Ui, session: &mut EditSession, commands: &mut Vec<Command>) {
    ui.spacing_mut().item_spacing.y = theme::SPACE_2;
    let size = vec2(
        ui.available_width(),
        ui.available_height() - theme::CONTROL - theme::SPACE_2,
    );
    let (frame, _) = ui.allocate_exact_size(size, Sense::hover());
    preview(ui, session, frame, commands);
    let time = format!(
        "{} / {}",
        tenths_text(session.position_us()),
        tenths_text(session.plan.total_us)
    );
    let enabled = session.enabled(Command::TogglePlay);
    let pressed = ui
        .add_enabled_ui(enabled, |ui| {
            widgets::playback_row(ui, session.playing.is_some(), &time)
        })
        .inner;
    if let Some(transport) = pressed {
        commands.push(match transport {
            Transport::First => Command::First,
            Transport::Previous => Command::Previous,
            Transport::Toggle => Command::TogglePlay,
            Transport::Next => Command::Next,
            Transport::Last => Command::Last,
        });
    }
}

fn preview(ui: &mut Ui, session: &mut EditSession, frame: Rect, commands: &mut Vec<Command>) {
    let radius = CornerRadius::same(theme::RADIUS_INNER);
    ui.painter().rect_filled(frame, radius, theme::SURFACE);
    ui.painter().rect_stroke(
        frame,
        radius,
        Stroke::new(theme::BORDER_WIDTH, theme::BORDER),
        StrokeKind::Inside,
    );
    let current = session.picture_key(session.cursor);
    let texture = match session.pictures.preview() {
        Some((_, Ok(texture))) => texture.clone(),
        Some((key, Err(_))) if *key == current => {
            // 틀 안에 얹기만 한다. 부모의 배치를 옮기면 재생 줄이 따라 올라온다.
            let line = ui
                .ctx()
                .fonts_mut(|fonts| fonts.row_height(&theme::bold(theme::BODY)));
            let height = line + theme::SPACE_2 + theme::CONTROL;
            let mut inside = frame.shrink(theme::SPACE_4);
            inside.min.y = frame.center().y - height / 2.0;
            let layout = Layout::top_down(Align::Center);
            let mut notice = ui.new_child(UiBuilder::new().max_rect(inside).layout(layout));
            notice.label(
                egui::RichText::new("프레임을 읽지 못했습니다")
                    .font(theme::bold(theme::BODY))
                    .color(theme::ACCENT),
            );
            if widgets::button(&mut notice, "다시 시도", Kind::Primary, None, None).clicked() {
                commands.push(Command::Retry);
            }
            return;
        }
        // 아직 풀지 못했으면 빈 틀만 둔다.
        _ => return,
    };
    let room = frame.shrink(theme::PREVIEW_INSET);
    let size = texture.size_vec2();
    let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
    let image = Rect::from_center_size(room.center(), size * scale);
    egui::Image::new(&texture).paint_at(ui, image);
    // 자르기 좌표는 원본 크기의 그림 위에서만 맞는다.
    let original = vec2(session.project.width as f32, session.project.height as f32);
    if session.crop.is_some() && size == original {
        crop_overlay(ui, session, image, scale);
    }
}

/// 원본 화소 좌표로 사각형을 끌어 고른다. 자르기 중의 그림은 원본 전체다.
fn crop_overlay(ui: &mut Ui, session: &mut EditSession, image: Rect, scale: f32) {
    let (width, height) = (session.project.width, session.project.height);
    let response = ui
        .interact(image, Id::unique("crop"), Sense::DRAG)
        .on_hover_cursor(CursorIcon::Crosshair);
    let pixel = |point: Pos2| {
        let at = (point - image.min) / scale;
        (
            at.x.round().clamp(0.0, width as f32) as u32,
            at.y.round().clamp(0.0, height as f32) as u32,
        )
    };
    let Some(draft) = &mut session.crop else {
        return;
    };
    if response.drag_started() {
        draft.start = ui.input(|input| input.pointer.press_origin()).map(pixel);
    }
    if (response.dragged() || response.drag_stopped())
        && let (Some(start), Some(point)) = (draft.start, response.interact_pointer_pos())
    {
        let end = pixel(point);
        let rect = Crop {
            x: start.0.min(end.0),
            y: start.1.min(end.1),
            width: start.0.abs_diff(end.0),
            height: start.1.abs_diff(end.1),
        };
        draft.rect = Some(rect.fitted(width, height));
    }
    if response.drag_stopped() {
        session.focus = Some(Focus::CropApply);
        ui.ctx().request_repaint();
    }
    let Some(rect) = draft.rect else {
        return;
    };
    let chosen = Rect::from_min_size(
        image.min + vec2(rect.x as f32, rect.y as f32) * scale,
        vec2(rect.width as f32, rect.height as f32) * scale,
    );
    let painter = ui.painter();
    for outside in [
        Rect::from_min_max(image.min, pos2(image.right(), chosen.top())),
        Rect::from_min_max(pos2(image.left(), chosen.bottom()), image.max),
        Rect::from_min_max(
            pos2(image.left(), chosen.top()),
            pos2(chosen.left(), chosen.bottom()),
        ),
        Rect::from_min_max(
            pos2(chosen.right(), chosen.top()),
            pos2(image.right(), chosen.bottom()),
        ),
    ] {
        if outside.is_positive() {
            painter.rect_filled(outside, 0.0, theme::SCRIM);
        }
    }
    painter.rect_stroke(
        chosen,
        0.0,
        Stroke::new(theme::FOCUS_STROKE, theme::ACCENT),
        StrokeKind::Outside,
    );
}

fn panel(
    ui: &mut Ui,
    session: &mut EditSession,
    focus: Option<Focus>,
    commands: &mut Vec<Command>,
) {
    ui.spacing_mut().item_spacing.y = theme::SPACE_2;
    let wide = |ui: &mut Ui, label: &str, kind| {
        widgets::button(ui, label, kind, None, Some(theme::PANEL_WIDTH))
    };
    if let Some(draft) = &session.crop {
        let status = match draft.rect {
            Some(rect) => egui::RichText::new(format!("{}×{}", rect.width, rect.height))
                .font(theme::bold(theme::BODY)),
            None => egui::RichText::new("자를 영역을 끌어 고르세요")
                .size(theme::META)
                .color(theme::MUTED),
        };
        line(ui, theme::CONTROL, |ui| ui.label(status));
        for (label, kind, command, own) in [
            ("적용", Kind::Primary, Command::ApplyCrop, Focus::CropApply),
            (
                "취소",
                Kind::Secondary,
                Command::CancelCrop,
                Focus::CropCancel,
            ),
        ] {
            press(ui, session, command, Some((focus, own)), commands, |ui| {
                wide(ui, label, kind)
            });
        }
        return;
    }
    for (label, command) in [
        ("지우기", Command::Delete),
        ("앞 지우기", Command::DeleteBefore),
        ("뒤 지우기", Command::DeleteAfter),
    ] {
        press(ui, session, command, None, commands, |ui| {
            wide(ui, label, Kind::Secondary)
        });
    }
    ui.add_space(theme::SPACE_2);
    delay(ui, session, focus, commands);
    ui.add_space(theme::SPACE_2);
    let (label, command) = match session.project.crop {
        Some(_) => ("자르기 해제", Command::ClearCrop),
        None => ("자르기", Command::StartCrop),
    };
    press(
        ui,
        session,
        command,
        Some((focus, Focus::Crop)),
        commands,
        |ui| wide(ui, label, Kind::Secondary),
    );
}

fn delay(
    ui: &mut Ui,
    session: &mut EditSession,
    focus: Option<Focus>,
    commands: &mut Vec<Command>,
) {
    let shown = (
        session.cursor,
        session.project.frames[session.cursor].delay_ms,
    );
    if session.delay_shown != Some(shown) {
        session.delay_shown = Some(shown);
        session.delay_text = shown.1.to_string();
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = theme::CAPTION_GAP;
        let caption = egui::RichText::new("지연")
            .size(theme::META)
            .color(theme::MUTED);
        line(ui, theme::CAPTION_HEIGHT, |ui| ui.label(caption));
        line(ui, theme::CONTROL, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let field = widgets::number_field(ui, "지연", &mut session.delay_text);
            if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                commands.push(Command::ApplyDelay);
                session.focus = Some(Focus::DelayApply);
            }
            ui.add_space(theme::UNIT_GAP);
            widgets::muted(ui, "ms");
            ui.add_space(theme::SPACE_2);
            let rest = ui.available_width();
            press(
                ui,
                session,
                Command::ApplyDelay,
                Some((focus, Focus::DelayApply)),
                commands,
                |ui| widgets::button(ui, "적용", Kind::Secondary, None, Some(rest)),
            );
        });
    });
}

/// 패널 폭의 정한 높이 한 줄. 내용은 세로 가운데에 왼쪽부터 놓는다.
fn line<R>(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui) -> R) {
    ui.allocate_ui_with_layout(
        vec2(theme::PANEL_WIDTH, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(height);
            content(ui);
        },
    );
}

fn confirm(ui: &Ui, session: &mut EditSession, focus: Option<Focus>, commands: &mut Vec<Command>) {
    let frame = Frame::new()
        .fill(theme::BACKGROUND)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::same(theme::DIALOG_PADDING as i8));
    Modal::new(Id::unique("discard"))
        .backdrop_color(theme::SCRIM)
        .frame(frame)
        .show(ui.ctx(), |ui| {
            ui.set_width(theme::DIALOG_WIDTH);
            ui.add(
                egui::Label::new(
                    egui::RichText::new("저장하지 않고 버릴까요?").font(theme::bold(theme::BODY)),
                )
                .halign(Align2::LEFT_TOP.x()),
            );
            ui.add_space(theme::SPACE_4);
            let half = (theme::DIALOG_WIDTH - theme::SPACE_2) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                let keep = widgets::button(ui, "돌아가기", Kind::Primary, None, Some(half));
                if focus == Some(Focus::Keep) {
                    if ui.is_sizing_pass() {
                        session.focus = focus;
                        ui.ctx().request_repaint();
                    } else {
                        keep.request_focus();
                    }
                }
                if keep.clicked() {
                    commands.push(Command::Keep);
                }
                if widgets::button(ui, "버리기", Kind::Secondary, None, Some(half)).clicked() {
                    commands.push(Command::Discard);
                }
            });
        });
}
