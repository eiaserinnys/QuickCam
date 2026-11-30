//! 글자 크기, 간격(4px 단계), 곡률, 색은 여기서만 정한다.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use quickcam_win::frame::FrameStyle;
use quickcam_win::overlay::OverlayStyle;

const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const ACCENT_RGB: [u8; 3] = [0xd6, 0x34, 0x3f];
const TEXT_RGB: [u8; 3] = [0x1c, 0x1e, 0x22];
const MUTED_RGB: [u8; 3] = [0x5b, 0x61, 0x6b];
const WHITE_RGB: [u8; 3] = [0xff, 0xff, 0xff];

pub const BACKGROUND: Color32 = rgb(WHITE_RGB);
pub const SURFACE: Color32 = rgb([0xf0, 0xf1, 0xf3]);
pub const SURFACE_HOVER: Color32 = rgb([0xe5, 0xe7, 0xea]);
pub const BORDER: Color32 = rgb([0xd9, 0xdc, 0xe0]);
pub const TEXT: Color32 = rgb(TEXT_RGB);
pub const MUTED: Color32 = rgb(MUTED_RGB);
pub const DISABLED: Color32 = rgb([0x9a, 0xa0, 0xa8]);
pub const ACCENT: Color32 = rgb(ACCENT_RGB);
pub const ACCENT_HOVER: Color32 = rgb([0xbf, 0x2c, 0x36]);
pub const ON_ACCENT: Color32 = rgb(WHITE_RGB);
/// 목록에서 미리보기에 보이는 줄의 바탕. 고리 모양은 키보드 초점에만 쓴다.
pub const CURRENT: Color32 = rgb([0xfa, 0xe7, 0xe8]);

pub const TITLE: f32 = 16.0;
pub const BODY: f32 = 14.0;
pub const META: f32 = 13.0;

pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;

/// 틀의 곡률. 단추와 칩은 높이의 절반, 안쪽 요소는 `max(R/2, R - 거리)`다.
pub const RADIUS: u8 = 24;
pub const RADIUS_INNER: u8 = 12;

pub const CONTROL: f32 = 32.0;
pub const SEGMENT: f32 = 24.0;
pub const ICON: f32 = 12.0;
pub const FOCUS_STROKE: f32 = 2.0;

pub const BAR_HEIGHT: f32 = CONTROL + 2.0 * SPACE_3;
/// 조작 막대와 녹화 틀 사이.
pub const BAR_GAP: f32 = SPACE_2;
pub const NUMBER_FIELD: f32 = 56.0;
pub const SAVE_WIDTH: f32 = 400.0;
pub const PREVIEW_HEIGHT: f32 = 160.0;
pub const PROGRESS_HEIGHT: f32 = 8.0;
/// 편집기 창의 처음 크기, 가장 작은 크기, 작업 영역에서 차지할 몫.
pub const EDITOR_SIZE: egui::Vec2 = egui::vec2(1000.0, 680.0);
pub const EDITOR_MIN_SIZE: egui::Vec2 = egui::vec2(760.0, 520.0);
pub const EDITOR_WORK_SHARE: f32 = 0.8;
pub const TOOLBAR_HEIGHT: f32 = CONTROL + 2.0 * SPACE_3;
pub const LIST_WIDTH: f32 = 176.0;
pub const PANEL_WIDTH: f32 = 168.0;
pub const THUMB: egui::Vec2 = egui::vec2(64.0, 40.0);
pub const ROW_HEIGHT: f32 = THUMB.y + 2.0 * SPACE_1;
pub const RADIUS_THUMB: u8 = RADIUS_INNER - SPACE_1 as u8;
pub const DIALOG_WIDTH: f32 = 280.0;
/// 대화상자 뒤와 자를 영역 바깥을 덮는다.
pub const SCRIM: Color32 = Color32::from_black_alpha(100);
/// 긴 목록의 지금 위치가 포인터 없이도 보이게 하는 스크롤 손잡이의 진하기.
pub const SCROLL_DORMANT_OPACITY: f32 = 0.5;

pub fn pill(height: f32) -> CornerRadius {
    CornerRadius::same((height / 2.0) as u8)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn frame_style() -> FrameStyle {
    FrameStyle {
        color: ACCENT_RGB,
        paused_color: MUTED_RGB,
        handle_color: WHITE_RGB,
        thickness: SPACE_2 as i32,
        corner: SPACE_6 as i32,
        middle: (SPACE_6 + SPACE_2) as i32,
    }
}

pub fn overlay_style() -> OverlayStyle {
    OverlayStyle {
        accent: ACCENT_RGB,
        label: TEXT_RGB,
        label_text: WHITE_RGB,
        dim_percent: 55,
        outline: FOCUS_STROKE as i32,
        font_size: BODY as i32,
        label_height: CONTROL as i32,
        padding: SPACE_3 as i32,
        gap: SPACE_2 as i32,
    }
}

/// 윈도우에 든 맑은 고딕을 쓴다. 글꼴을 배포물에 넣지 않는다.
pub fn install(context: &egui::Context) -> anyhow::Result<()> {
    let folder = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
    )
    .join("Fonts");
    let load = |names: &[&str]| -> anyhow::Result<FontData> {
        let bytes = names
            .iter()
            .find_map(|name| std::fs::read(folder.join(name)).ok())
            .ok_or_else(|| anyhow::anyhow!("글꼴을 찾지 못했습니다: {names:?}"))?;
        Ok(FontData::from_owned(bytes))
    };
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "regular".into(),
        Arc::new(load(&["malgun.ttf", "segoeui.ttf"])?),
    );
    fonts.font_data.insert(
        "bold".into(),
        Arc::new(load(&["malgunbd.ttf", "segoeuib.ttf"])?),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["regular".into()]);
    }
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["bold".into(), "regular".into()],
    );
    context.set_fonts(fonts);

    context.set_theme(egui::Theme::Light);
    context.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, bold(TITLE)),
            (TextStyle::Body, font(BODY)),
            (TextStyle::Button, font(BODY)),
            (TextStyle::Monospace, font(BODY)),
            (TextStyle::Small, font(META)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_2);
        style.interaction.selectable_labels = false;
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.window_fill = BACKGROUND;
        style.visuals.selection.bg_fill = SURFACE_HOVER;
        style.visuals.selection.stroke = egui::Stroke::new(FOCUS_STROKE, ACCENT);
        style.visuals.text_cursor.stroke = egui::Stroke::new(FOCUS_STROKE, ACCENT);
    });
    Ok(())
}
