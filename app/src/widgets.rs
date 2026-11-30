//! 알약 단추, 아이콘 단추, 세그먼트, 스위치, 숫자 칸, 프레임 목록 줄, 재생 줄.

use egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rect, Response, Role, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, WidgetInfo, pos2, vec2,
};

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Record,
    Pause,
    Play,
    Stop,
    Close,
    Undo,
    Redo,
    First,
    Previous,
    Next,
    Last,
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: CornerRadius, color: Color32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(theme::FOCUS_STROKE),
            radius + CornerRadius::same(theme::FOCUS_STROKE as u8),
            Stroke::new(theme::FOCUS_STROKE, color),
            StrokeKind::Inside,
        );
    }
}

fn paint_icon(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new(theme::FOCUS_STROKE, color);
    match icon {
        Icon::Record => {
            painter.circle_filled(rect.center(), rect.width() / 2.0, color);
        }
        Icon::Stop => {
            painter.rect_filled(rect.shrink(1.0), CornerRadius::same(2), color);
        }
        Icon::Pause => {
            let bar = vec2(rect.width() / 3.0, rect.height());
            for left in [rect.left(), rect.right() - bar.x] {
                painter.rect_filled(
                    Rect::from_min_size(pos2(left, rect.top()), bar),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![rect.left_top(), rect.right_center(), rect.left_bottom()],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Close => {
            let cross = rect.shrink(1.0);
            painter.line_segment([cross.left_top(), cross.right_bottom()], stroke);
            painter.line_segment([cross.right_top(), cross.left_bottom()], stroke);
        }
        Icon::Undo | Icon::Redo => {
            // 오른쪽으로 부푼 갈고리 화살표. 다시 하기는 좌우를 뒤집는다.
            let flip = icon == Icon::Redo;
            let at = |x: f32, y: f32| {
                let x = if flip { rect.width() - x } else { x };
                rect.min + vec2(x, y)
            };
            let (top, bottom) = (3.0, rect.height() - 1.0);
            let (turn, radius) = (rect.width() - 5.0, (bottom - top) / 2.0);
            let mut line = vec![at(1.0, top)];
            line.extend((0..=8).map(|step| {
                let angle = std::f32::consts::PI * (step as f32 / 8.0 - 0.5);
                at(
                    turn + radius * angle.cos(),
                    top + radius * (1.0 + angle.sin()),
                )
            }));
            line.push(at(4.0, bottom));
            painter.add(egui::Shape::line(line, stroke));
            painter.add(egui::Shape::line(
                vec![at(4.0, 0.0), at(1.0, top), at(4.0, 6.0)],
                stroke,
            ));
        }
        Icon::Previous | Icon::Next => {
            let side = if icon == Icon::Next { 3.0 } else { -3.0 };
            let center = rect.center();
            painter.add(egui::Shape::line(
                vec![
                    center + vec2(-side / 2.0 - side / 6.0, -5.0),
                    center + vec2(side / 2.0 + side / 6.0, 0.0),
                    center + vec2(-side / 2.0 - side / 6.0, 5.0),
                ],
                stroke,
            ));
        }
        Icon::First | Icon::Last => {
            let last = icon == Icon::Last;
            let at = |x: f32, y: f32| {
                let x = if last { rect.width() - x } else { x };
                rect.min + vec2(x, y)
            };
            painter.line_segment([at(1.0, 1.0), at(1.0, rect.height() - 1.0)], stroke);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    at(3.0, rect.height() / 2.0),
                    at(rect.width(), 1.0),
                    at(rect.width(), rect.height() - 1.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
}

pub fn button(
    ui: &mut Ui,
    label: &str,
    kind: Kind,
    icon: Option<Icon>,
    width: Option<f32>,
) -> Response {
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        match kind {
            Kind::Primary => theme::bold(theme::BODY),
            Kind::Secondary => theme::font(theme::BODY),
        },
        Color32::PLACEHOLDER,
    );
    let icon_width = icon.map_or(0.0, |_| theme::ICON + theme::SPACE_2);
    let content = galley.size().x + icon_width;
    let size = vec2(
        width.unwrap_or(content + 2.0 * theme::SPACE_3),
        theme::CONTROL,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (fill, text) = match (kind, enabled, response.hovered()) {
        (_, false, _) => (theme::SURFACE, theme::DISABLED),
        (Kind::Primary, true, false) => (theme::ACCENT, theme::ON_ACCENT),
        (Kind::Primary, true, true) => (theme::ACCENT_HOVER, theme::ON_ACCENT),
        (Kind::Secondary, true, false) => (theme::SURFACE, theme::TEXT),
        (Kind::Secondary, true, true) => (theme::SURFACE_HOVER, theme::TEXT),
    };
    let radius = theme::pill(rect.height());
    ui.painter().rect_filled(rect, radius, fill);
    let mut left = rect.center().x - content / 2.0;
    if let Some(icon) = icon {
        let area = Rect::from_center_size(
            pos2(left + theme::ICON / 2.0, rect.center().y),
            vec2(theme::ICON, theme::ICON),
        );
        paint_icon(ui, icon, area, text);
        left += icon_width;
    }
    ui.painter().galley(
        pos2(left, rect.center().y - galley.size().y / 2.0),
        galley,
        text,
    );
    let ring = match kind {
        Kind::Primary => theme::TEXT,
        Kind::Secondary => theme::ACCENT,
    };
    focus_ring(ui, &response, rect, radius, ring);
    response
}

pub fn icon_button(ui: &mut Ui, label: &str, icon: Icon) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) =
        ui.allocate_exact_size(vec2(theme::CONTROL, theme::CONTROL), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let radius = theme::pill(rect.height());
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, radius, theme::SURFACE);
    }
    let area = Rect::from_center_size(rect.center(), vec2(theme::ICON, theme::ICON));
    let color = match (enabled, icon) {
        (false, _) => theme::DISABLED,
        (true, Icon::Close) => theme::MUTED,
        (true, _) => theme::TEXT,
    };
    paint_icon(ui, icon, area, color);
    focus_ring(ui, &response, rect, radius, theme::ACCENT);
    response
}

/// 알약 틀 안의 선택지. 돌려주는 값은 누른 칸의 번호와 그 칸의 응답이다.
pub fn segmented(ui: &mut Ui, options: &[&str], selected: Option<usize>) -> Vec<Response> {
    let enabled = ui.is_enabled();
    let galleys: Vec<_> = options
        .iter()
        .map(|option| {
            ui.painter().layout_no_wrap(
                (*option).to_owned(),
                theme::font(theme::BODY),
                Color32::PLACEHOLDER,
            )
        })
        .collect();
    let widths: Vec<f32> = galleys
        .iter()
        .map(|galley| (galley.size().x + 2.0 * theme::SPACE_2).max(theme::CONTROL))
        .collect();
    let inset = (theme::CONTROL - theme::SEGMENT) / 2.0;
    let total = widths.iter().sum::<f32>() + 2.0 * inset;
    let (track, _) = ui.allocate_exact_size(vec2(total, theme::CONTROL), Sense::hover());
    ui.painter()
        .rect_filled(track, theme::pill(track.height()), theme::SURFACE);
    let mut left = track.left() + inset;
    let id = ui.scope_id().with(("segmented", options));
    let mut responses = Vec::with_capacity(options.len());
    for (index, (galley, width)) in galleys.into_iter().zip(widths).enumerate() {
        let rect =
            Rect::from_min_size(pos2(left, track.top() + inset), vec2(width, theme::SEGMENT));
        left += width;
        let response = ui.interact(rect, id.with(index), Sense::click());
        let chosen = selected == Some(index);
        response.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, enabled, chosen, options[index])
        });
        let radius = theme::pill(rect.height());
        if chosen {
            ui.painter().rect(
                rect,
                radius,
                theme::BACKGROUND,
                Stroke::new(1.0, theme::BORDER),
                StrokeKind::Inside,
            );
        } else if response.hovered() && enabled {
            ui.painter().rect_filled(rect, radius, theme::SURFACE_HOVER);
        }
        let color = match (enabled, chosen) {
            (false, _) => theme::DISABLED,
            (true, true) => theme::TEXT,
            (true, false) => theme::MUTED,
        };
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, color);
        focus_ring(ui, &response, rect, radius, theme::ACCENT);
        responses.push(response);
    }
    responses
}

pub fn toggle(ui: &mut Ui, label: &str, on: bool) -> Response {
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        theme::font(theme::BODY),
        Color32::PLACEHOLDER,
    );
    let knob_track = vec2(theme::CONTROL, theme::SPACE_4 + theme::SPACE_1);
    let size = vec2(
        knob_track.x + theme::SPACE_2 + galley.size().x + 2.0 * theme::SPACE_2,
        theme::CONTROL,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, label));
    let radius = theme::pill(rect.height());
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, radius, theme::SURFACE);
    }
    let track = Rect::from_min_size(
        pos2(
            rect.left() + theme::SPACE_2,
            rect.center().y - knob_track.y / 2.0,
        ),
        knob_track,
    );
    let fill = if on && enabled {
        theme::ACCENT
    } else {
        theme::DISABLED
    };
    ui.painter()
        .rect_filled(track, theme::pill(track.height()), fill);
    let radius_knob = track.height() / 2.0 - 2.0;
    let x = if on {
        track.right() - radius_knob - 2.0
    } else {
        track.left() + radius_knob + 2.0
    };
    ui.painter()
        .circle_filled(pos2(x, track.center().y), radius_knob, theme::BACKGROUND);
    let color = if enabled {
        theme::TEXT
    } else {
        theme::DISABLED
    };
    ui.painter().galley(
        pos2(
            track.right() + theme::SPACE_2,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    focus_ring(ui, &response, rect, radius, theme::ACCENT);
    response
}

/// 가운데 정렬 숫자 칸. 응답의 `lost_focus`에서 값을 확정한다.
pub fn number_field(ui: &mut Ui, label: &str, text: &mut String) -> Response {
    let enabled = ui.is_enabled();
    let (rect, _) =
        ui.allocate_exact_size(vec2(theme::NUMBER_FIELD, theme::CONTROL), Sense::hover());
    let radius = CornerRadius::same(theme::RADIUS_INNER);
    ui.painter().rect_filled(rect, radius, theme::SURFACE);
    let response = ui.put(
        rect,
        egui::TextEdit::singleline(text)
            .frame(egui::Frame::NONE)
            .font(theme::font(theme::BODY))
            .char_limit(5)
            .desired_width(rect.width())
            .align(Align2::CENTER_CENTER)
            .margin(egui::Margin::ZERO),
    );
    response.widget_info(|| WidgetInfo::text_edit(enabled, text.as_str(), text.as_str(), ""));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    focus_ring(ui, &response, rect, radius, theme::ACCENT);
    response
}

/// 입력 칸 사이의 곱하기 표처럼 흐린 짧은 글.
pub fn muted(ui: &mut Ui, text: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), theme::font(theme::META), theme::MUTED);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x, theme::CONTROL), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::font(theme::META),
        theme::MUTED,
    );
}

/// 프레임 목록 한 줄: 썸네일, 번호, 지연. 선택 이동은 키가 맡아 초점을 받지 않는다.
pub fn frame_row(
    ui: &mut Ui,
    thumb: Option<&TextureHandle>,
    picture: egui::Vec2,
    number: usize,
    delay_ms: u32,
    selected: bool,
    current: bool,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW_HEIGHT), Sense::CLICK);
    response.widget_info(|| {
        WidgetInfo::selected(
            Role::ListBoxOption,
            true,
            selected,
            format!("프레임 {number}"),
        )
    });
    let radius = CornerRadius::same(theme::RADIUS_INNER);
    let fill = if current {
        Some(theme::CURRENT)
    } else if selected {
        Some(theme::SURFACE_HOVER)
    } else {
        response.hovered().then_some(theme::SURFACE)
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, radius, fill);
    }
    let area = Rect::from_min_size(
        rect.min + vec2(theme::SPACE_1, theme::SPACE_1),
        theme::THUMB,
    );
    let fit = (area.width() / picture.x).min(area.height() / picture.y);
    let slot = Rect::from_center_size(area.center(), picture * fit);
    let corner = CornerRadius::same(theme::RADIUS_THUMB);
    match thumb {
        Some(texture) => egui::Image::new(texture)
            .corner_radius(corner)
            .paint_at(ui, slot),
        None => {
            ui.painter().rect_filled(slot, corner, theme::SURFACE);
        }
    }
    let left = area.right() + theme::SPACE_2;
    ui.painter().text(
        pos2(left, rect.center().y),
        Align2::LEFT_BOTTOM,
        number.to_string(),
        if current {
            theme::bold(theme::BODY)
        } else {
            theme::font(theme::BODY)
        },
        theme::TEXT,
    );
    ui.painter().text(
        pos2(left, rect.center().y),
        Align2::LEFT_TOP,
        format!("{delay_ms} ms"),
        theme::font(theme::META),
        theme::MUTED,
    );
    response
}

#[derive(Clone, Copy)]
pub enum Transport {
    First,
    Previous,
    Toggle,
    Next,
    Last,
}

/// 처음, 이전, 재생/멈춤, 다음, 끝 단추와 오른쪽 끝의 시간.
pub fn playback_row(ui: &mut Ui, playing: bool, time: &str) -> Option<Transport> {
    let mut pressed = None;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), theme::CONTROL),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_1;
            let toggle = if playing {
                ("멈춤", Icon::Pause)
            } else {
                ("재생", Icon::Play)
            };
            for ((label, icon), transport) in [
                (("처음", Icon::First), Transport::First),
                (("이전", Icon::Previous), Transport::Previous),
                (toggle, Transport::Toggle),
                (("다음", Icon::Next), Transport::Next),
                (("끝", Icon::Last), Transport::Last),
            ] {
                if icon_button(ui, label, icon).clicked() {
                    pressed = Some(transport);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(time)
                        .size(theme::META)
                        .color(theme::MUTED),
                );
            });
        },
    );
    pressed
}
