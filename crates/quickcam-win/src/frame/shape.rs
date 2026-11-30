//! 틀의 손잡이 위치, 끌기 계산, 그리기.

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT,
};

use super::{State, draggable, with_state};
use crate::screen::{self, Rect};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Zone {
    /// 가로는 -1(왼쪽 변), 0, 1(오른쪽 변), 세로도 같다. 둘 다 0이면 옮기기.
    pub(super) x: i8,
    pub(super) y: i8,
}

pub(super) struct Drag {
    pub(super) zone: Zone,
    pub(super) from: POINT,
    pub(super) region: Rect,
}

pub(super) fn zone_at(state: &State, x: i32, y: i32) -> Zone {
    let corner = (state.style.corner as f32 * state.scale) as i32;
    let middle = (state.style.middle as f32 * state.scale) as i32;
    let thickness = (state.style.thickness as f32 * state.scale).round() as i32;
    let (width, height) = (state.outer.width, state.outer.height);
    let near = |value: i32, length: i32| -> i8 {
        if value < corner {
            -1
        } else if value >= length - corner {
            1
        } else {
            0
        }
    };
    let (column, row) = (near(x, width), near(y, height));
    if column != 0 && row != 0 {
        return Zone { x: column, y: row };
    }
    let on_horizontal = y < thickness || y >= height - thickness;
    if on_horizontal && (x - width / 2).abs() <= middle / 2 {
        let y = if y < height / 2 { -1 } else { 1 };
        return Zone { x: 0, y };
    }
    if !on_horizontal && (y - height / 2).abs() <= middle / 2 {
        let x = if x < width / 2 { -1 } else { 1 };
        return Zone { x, y: 0 };
    }
    Zone { x: 0, y: 0 }
}

pub(super) fn dragged_region(drag: &Drag, to: POINT, current: Rect) -> Rect {
    let (dx, dy) = (to.x - drag.from.x, to.y - drag.from.y);
    let mut region = drag.region;
    let side = screen::MIN_SIDE;
    match drag.zone {
        Zone { x: 0, y: 0 } => {
            region.x += dx;
            region.y += dy;
        }
        zone => {
            if zone.x < 0 {
                let moved = dx.min(region.width - side);
                region.x += moved;
                region.width -= moved;
            } else if zone.x > 0 {
                region.width = (region.width + dx).max(side);
            }
            if zone.y < 0 {
                let moved = dy.min(region.height - side);
                region.y += moved;
                region.height -= moved;
            } else if zone.y > 0 {
                region.height = (region.height + dy).max(side);
            }
        }
    }
    let Ok(monitor) = screen::monitor_for_drag(region, current) else {
        return region;
    };
    if drag.zone == (Zone { x: 0, y: 0 }) {
        return region.clamped_into(monitor.rect);
    }
    // 크기를 바꿀 때는 잡지 않은 변을 그대로 두고 모니터 밖으로 나간 만큼만 자른다.
    let left = region.x.max(monitor.rect.x);
    let top = region.y.max(monitor.rect.y);
    Rect {
        x: left,
        y: top,
        width: region.right().min(monitor.rect.right()) - left,
        height: region.bottom().min(monitor.rect.bottom()) - top,
    }
    .clamped_into(monitor.rect)
}

pub(super) fn paint(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let context = unsafe { BeginPaint(hwnd, &mut paint) };
    with_state(|state| unsafe {
        let brush = |[r, g, b]: [u8; 3]| {
            CreateSolidBrush(COLORREF(
                u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16,
            ))
        };
        let (width, height) = (state.outer.width, state.outer.height);
        let all = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let color = brush(if state.paused {
            state.style.paused_color
        } else {
            state.style.color
        });
        FillRect(context, &all, color);
        let _ = DeleteObject(color.into());
        if !draggable(state) {
            return;
        }
        let thickness = (state.style.thickness as f32 * state.scale).round() as i32;
        let corner = (state.style.corner as f32 * state.scale) as i32;
        let middle = (state.style.middle as f32 * state.scale) as i32;
        let inset = (thickness / 4).max(1);
        let white = brush(state.style.handle_color);
        let mark = |left: i32, top: i32, right: i32, bottom: i32| {
            let area = RECT {
                left,
                top,
                right,
                bottom,
            };
            FillRect(context, &area, white);
        };
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let horizontal_x = if x == 0 { inset } else { width - corner };
            let horizontal_y = if y == 0 {
                inset
            } else {
                height - thickness + inset
            };
            mark(
                horizontal_x,
                horizontal_y,
                horizontal_x + corner - inset,
                horizontal_y + thickness - 2 * inset,
            );
            let vertical_x = if x == 0 {
                inset
            } else {
                width - thickness + inset
            };
            let vertical_y = if y == 0 { inset } else { height - corner };
            mark(
                vertical_x,
                vertical_y,
                vertical_x + thickness - 2 * inset,
                vertical_y + corner - inset,
            );
        }
        for y in [inset, height - thickness + inset] {
            mark(
                (width - middle) / 2,
                y,
                (width + middle) / 2,
                y + thickness - 2 * inset,
            );
        }
        for x in [inset, width - thickness + inset] {
            mark(
                x,
                (height - middle) / 2,
                x + thickness - 2 * inset,
                (height + middle) / 2,
            );
        }
        let _ = DeleteObject(white.into());
    });
    let _ = unsafe { EndPaint(hwnd, &paint) };
}
