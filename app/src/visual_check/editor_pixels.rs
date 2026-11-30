//! 편집기 그림의 화소로 재는 것: 목록 줄의 고리 모양, 썸네일 둘레, 스크롤 손잡이 길이.

use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;

use super::editor_scenes::Editor;
use crate::script::{Checks, record};
use crate::theme;

/// 스크롤 영역 가장자리의 흐림.
const FADE: f32 = 20.0;
/// 목록 손잡이 자리의 폭.
const HANDLE_SPACE: f32 = 8.0;

type Pixel = [u8; 3];

fn differs(a: Pixel, b: Pixel) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

fn rgb(color: egui::Color32) -> Pixel {
    [color.r(), color.g(), color.b()]
}

/// 흐림에 걸리지 않고 온전히 보이는 목록 줄. 흐림은 더 넘길 것이 있는 쪽에만 생긴다.
fn rows(harness: &Editor, height: f32) -> Vec<Rect> {
    let session = &harness.state().session;
    let count = session.project().frames.len() as f32;
    let content = count * (theme::ROW_HEIGHT + theme::SPACE_1) - theme::SPACE_1;
    let bottom = height - theme::SPACE_4;
    let hidden = content - (bottom - theme::TOOLBAR_HEIGHT) - session.list_offset();
    let fade = |more: bool| if more { FADE } else { 0.0 };
    let top = theme::TOOLBAR_HEIGHT + fade(session.list_offset() > 0.5);
    let bottom = bottom - fade(hidden > 0.5);
    harness
        .root()
        .query_all_by(|node| node.role() == Role::ListBoxOption)
        .map(|node| node.rect())
        .filter(|row| row.top() >= top - 0.5 && row.bottom() <= bottom + 0.5)
        .collect()
}

/// 줄 테두리 안쪽 1px 띠의 곧은 부분.
fn band(row: Rect) -> Vec<(f32, f32)> {
    let corner = f32::from(theme::RADIUS_INNER);
    let across = (row.left() + corner) as i32..(row.right() - corner) as i32;
    let down = (row.top() + corner) as i32..(row.bottom() - corner) as i32;
    across
        .flat_map(|x| [(x as f32, row.top() + 1.0), (x as f32, row.bottom() - 1.0)])
        .chain(down.flat_map(|y| [(row.left() + 1.0, y as f32), (row.right() - 1.0, y as f32)]))
        .collect()
}

pub(super) fn check(harness: &mut Editor, file: &str, scale: f32, long: bool, checks: &Checks) {
    let image = match harness.render() {
        Ok(image) => image,
        Err(error) => return record(checks, &format!("화소: {file}"), false, error),
    };
    let size = vec2(image.width() as f32, image.height() as f32) / scale;
    let at = |x: f32, y: f32| -> Pixel {
        let x = ((x * scale) as u32).min(image.width() - 1);
        let y = ((y * scale) as u32).min(image.height() - 1);
        let pixel = image.get_pixel(x, y).0;
        [pixel[0], pixel[1], pixel[2]]
    };
    let rows = rows(harness, size.y);

    let ringed = rows
        .iter()
        .filter(|&&row| {
            band(row).into_iter().any(|(x, y)| {
                [theme::ACCENT, theme::TEXT]
                    .iter()
                    .any(|&ring| differs(at(x, y), rgb(ring)) <= 40)
            })
        })
        .count();
    let current = format!("프레임 {}", harness.state().session.cursor() + 1);
    let measured = harness
        .query_by_label(&current)
        .is_some_and(|row| rows.contains(&row.rect()));
    record(
        checks,
        &format!("목록: 줄에 초점 고리 모양이 없다: {file}"),
        measured && ringed == 0,
        format!(
            "줄 {}개 중 고리 {ringed}개, 현재 줄 포함 {measured}",
            rows.len()
        ),
    );

    let session = &harness.state().session;
    let (cursor, selected) = (session.cursor(), session.selected().clone());
    let wrong = (0..session.project().frames.len())
        .filter_map(|index| {
            let label = format!("프레임 {}", index + 1);
            let row = harness.query_by_label(&label)?.rect();
            let shown = rows.contains(&row);
            let wanted = if index == cursor {
                theme::CURRENT
            } else if selected.contains(&index) {
                theme::SURFACE_HOVER
            } else {
                theme::BACKGROUND
            };
            let found = shown.then(|| at(row.right() - theme::SPACE_2, row.center().y))?;
            (differs(found, rgb(wanted)) > 3).then(|| format!("{label} {found:?}"))
        })
        .collect::<Vec<_>>();
    record(
        checks,
        &format!("목록: 현재 줄, 고른 줄, 나머지 줄의 바탕: {file}"),
        wrong.is_empty(),
        wrong.join("; "),
    );

    let (width, height) = harness.state().session.project().output_size();
    let picture = vec2(width as f32, height as f32);
    let fit = (theme::THUMB.x / picture.x).min(theme::THUMB.y / picture.y);
    let bad = rows
        .iter()
        .filter(|row| {
            let center = row.min + vec2(theme::SPACE_1, theme::SPACE_1) + theme::THUMB / 2.0;
            let thumb = Rect::from_center_size(center, picture * fit);
            let behind = at(row.right() - theme::SPACE_2, row.center().y);
            let mut outside = Vec::new();
            if thumb.height() < theme::THUMB.y - 1.0 {
                outside.push(pos2(center.x, thumb.top() - 1.0));
                outside.push(pos2(center.x, thumb.bottom() + 1.0));
            }
            if thumb.width() < theme::THUMB.x - 1.0 {
                outside.push(pos2(thumb.left() - 1.0, center.y));
                outside.push(pos2(thumb.right() + 1.0, center.y));
            }
            outside
                .into_iter()
                .any(|point| differs(at(point.x, point.y), behind) > 3)
        })
        .count();
    record(
        checks,
        &format!("목록: 썸네일 둘레 1px 밖은 줄 바탕색: {file}"),
        !rows.is_empty() && bad == 0,
        format!("줄 {}개 중 어긋남 {bad}개", rows.len()),
    );

    if long {
        let right = theme::SPACE_4 + theme::LIST_WIDTH;
        let columns = ((right - HANDLE_SPACE) * scale) as u32..(right * scale) as u32;
        let lines =
            (theme::TOOLBAR_HEIGHT * scale) as u32..((size.y - theme::SPACE_4) * scale) as u32;
        let longest = columns
            .map(|x| {
                let mut best = 0;
                let mut run = 0;
                for y in lines.clone() {
                    let pixel = image.get_pixel(x, y).0;
                    let painted =
                        differs([pixel[0], pixel[1], pixel[2]], rgb(theme::BACKGROUND)) > 8;
                    run = if painted { run + 1 } else { 0 };
                    best = best.max(run);
                }
                best
            })
            .max()
            .unwrap_or(0);
        let wanted = (theme::CONTROL - 3.0) * scale;
        record(
            checks,
            &format!("긴 목록: 스크롤 손잡이 길이: {file}"),
            longest as f32 >= wanted,
            format!("{longest}px (기대 {wanted} 이상)"),
        );
    }
}
