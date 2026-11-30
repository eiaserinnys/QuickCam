//! egui_kittest 화면에서 재는 것: 파일 이름, 넘침과 겹침, 초점, Tab 순서.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

pub(super) fn file_name(name: &str, scale: f32) -> String {
    if scale == 1.0 {
        format!("{name}.png")
    } else {
        format!("{name}@150.png")
    }
}

/// 창 밖으로 나간 요소와 서로 겹친 단추를 찾는다.
pub(super) fn layout_problems<S>(harness: &Harness<'_, S>, window: egui::Rect) -> Vec<String> {
    let bounds = window.expand(0.5);
    let mut problems = Vec::new();
    let mut buttons: Vec<(String, egui::Rect)> = Vec::new();
    let mut found = 0;
    for node in harness.root().query_all_by(|_| true) {
        let data = node.accesskit_node();
        let Some(label) = data.label().or_else(|| data.value()) else {
            continue;
        };
        let rect = node.rect();
        found += 1;
        use egui::accesskit::Role;
        // 목록 줄은 스크롤 영역 위아래에서 잘리므로 좌우만 본다.
        let inside = if data.role() == Role::ListBoxOption {
            bounds.x_range().contains(rect.left()) && bounds.x_range().contains(rect.right())
        } else {
            bounds.contains_rect(rect)
        };
        if !inside {
            problems.push(format!("창 밖: {label} {rect:?}"));
        }
        if rect.width() < 1.0 || rect.height() < 1.0 {
            problems.push(format!("크기 0: {label}"));
        }
        if matches!(
            data.role(),
            Role::Button | Role::RadioButton | Role::CheckBox
        ) {
            for (other, taken) in &buttons {
                if taken.shrink(0.5).intersects(rect.shrink(0.5)) {
                    problems.push(format!("겹침: {label} / {other}"));
                }
            }
            buttons.push((label, rect));
        }
    }
    if found == 0 {
        problems.push("요소를 하나도 찾지 못했습니다".into());
    }
    problems
}

pub(super) fn focused_label<S>(harness: &Harness<'_, S>) -> String {
    harness
        .root()
        .query_all_by(|node| node.is_focused())
        .find_map(|node| {
            let data = node.accesskit_node();
            data.label().or_else(|| data.value())
        })
        .unwrap_or_default()
}

pub(super) fn tab_order<S>(harness: &mut Harness<'_, S>, count: usize) -> Vec<String> {
    (0..count)
        .map(|_| {
            harness.key_press(Key::Tab);
            harness.run_steps(2);
            focused_label(harness)
        })
        .collect()
}
