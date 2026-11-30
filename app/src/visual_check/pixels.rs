//! 그린 그림의 화소에서 글 획과 상자의 자리를 찾는다.

use egui::{Pos2, Rect};
use image::RgbaImage;

pub(super) fn differs(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

/// pt 구간에 중심이 드는 화소 번호.
pub(super) fn pixels(from: f32, to: f32, scale: f32) -> std::ops::Range<u32> {
    (from * scale).round().max(0.0) as u32..(to * scale).round().max(0.0) as u32
}

pub(super) fn sample(image: &RgbaImage, at: Pos2, scale: f32) -> [u8; 4] {
    image
        .get_pixel((at.x * scale) as u32, (at.y * scale) as u32)
        .0
}

/// 구간 안에서 바탕과 가장 많이 다른 화소의 차이.
pub(super) fn strongest(image: &RgbaImage, area: Rect, behind: [u8; 4], scale: f32) -> u8 {
    pixels(area.top(), area.bottom(), scale)
        .flat_map(|y| pixels(area.left(), area.right(), scale).map(move |x| (x, y)))
        .map(|(x, y)| differs(image.get_pixel(x, y).0, behind))
        .max()
        .unwrap_or(0)
}

/// 구간 안에서 바탕과 `least` 넘게 다른 화소의 위아래 끝 가운데(px).
pub(super) fn ink_middle(
    image: &RgbaImage,
    area: Rect,
    behind: [u8; 4],
    least: u8,
    scale: f32,
) -> Option<f32> {
    ink_rows(image, area, behind, least, scale).map(|(first, last)| (first + last + 1) as f32 / 2.0)
}

/// 구간 안에서 바탕과 `least` 넘게 다른 화소의 첫 줄과 끝 줄(px).
pub(super) fn ink_rows(
    image: &RgbaImage,
    area: Rect,
    behind: [u8; 4],
    least: u8,
    scale: f32,
) -> Option<(u32, u32)> {
    let columns = pixels(area.left(), area.right(), scale);
    let rows: Vec<u32> = pixels(area.top(), area.bottom(), scale)
        .filter(|&y| {
            columns
                .clone()
                .any(|x| differs(image.get_pixel(x, y).0, behind) > least)
        })
        .collect();
    Some((*rows.first()?, *rows.last()?))
}

/// 막대 안에서 흰 바탕이 아닌 세로줄이 이어진 구간(px).
pub(super) fn painted_runs(image: &RgbaImage, area: Rect, scale: f32) -> Vec<(u32, u32)> {
    let white = [255; 4];
    let joined = (3.0 * scale) as u32;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in pixels(area.left(), area.right(), scale) {
        let painted = pixels(area.top(), area.bottom(), scale)
            .any(|y| differs(image.get_pixel(x, y).0, white) > 6);
        if !painted {
            continue;
        }
        match runs.last_mut() {
            Some((_, end)) if x - *end < joined => *end = x + 1,
            _ => runs.push((x, x + 1)),
        }
    }
    runs
}
