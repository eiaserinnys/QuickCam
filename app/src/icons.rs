//! 단추 안의 12×12 아이콘 그림.

use egui::{Color32, CornerRadius, Rect, Stroke, Ui, pos2, vec2};

use crate::theme;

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

pub fn paint_icon(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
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
