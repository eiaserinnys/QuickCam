//! 글자 크기, 간격(4px 단계), 곡률, 색은 여기서만 정한다.

use std::sync::{Arc, OnceLock};

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use quickcam_win::frame::FrameStyle;
use quickcam_win::overlay::OverlayStyle;

const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

static PRETENDARD: &[u8] = include_bytes!("../assets/fonts/Pretendard-Regular.otf");
static PRETENDARD_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Pretendard-SemiBold.otf");

const REGULAR: &str = "pretendard";
const SEMIBOLD: &str = "pretendard-semibold";
const FALLBACK: &str = "malgun";

/// 녹화 덮개(GDI)가 쓸 수 있게 Pretendard를 이 프로세스에 등록했는지.
static OVERLAY_FONT_REGISTERED: OnceLock<bool> = OnceLock::new();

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
pub const BORDER_WIDTH: f32 = 1.0;

/// 상자 안 아이콘과 글 사이, 단추 글 양옆, 세그먼트 칸 글 양옆.
pub const ICON_TEXT_GAP: f32 = SPACE_2;
pub const BUTTON_PADDING: f32 = SPACE_3;
pub const SEGMENT_PADDING: f32 = SPACE_2;
/// 상자와 그 단위 글자 사이.
pub const UNIT_GAP: f32 = SPACE_1;

pub const TOGGLE_TRACK: egui::Vec2 = egui::vec2(CONTROL, SPACE_4 + SPACE_1);
/// 칩 가장자리와 트랙 사이. 위아래 여백과 같다.
pub const TOGGLE_INSET: f32 = (CONTROL - TOGGLE_TRACK.y) / 2.0;
pub const TOGGLE_KNOB_INSET: f32 = 2.0;

pub const BAR_PADDING: f32 = SPACE_3;
pub const BAR_HEIGHT: f32 = CONTROL + 2.0 * BAR_PADDING + 2.0 * BORDER_WIDTH;
/// 안의 알약 단추와 동심인 반원.
pub const BAR_RADIUS: f32 = BAR_HEIGHT / 2.0;
pub const BAR_GROUP_GAP: f32 = SPACE_3;
pub const ERROR_WIDTH: f32 = 360.0;
/// 조작 막대와 녹화 틀 사이.
pub const BAR_GAP: f32 = SPACE_2;
pub const NUMBER_FIELD: f32 = 56.0;
pub const SAVE_WIDTH: f32 = 400.0;
pub const PREVIEW_HEIGHT: f32 = 160.0;
pub const PROGRESS_HEIGHT: f32 = 8.0;
pub const SAVE_LABEL_WIDTH: f32 = 80.0;
pub const SAVE_STATUS_HEIGHT: f32 = SPACE_6;
pub const SAVE_FOOTER_HEIGHT: f32 = SAVE_STATUS_HEIGHT + SPACE_2 + CONTROL;
/// 편집기 창의 처음 크기, 가장 작은 크기, 작업 영역에서 차지할 몫.
pub const EDITOR_SIZE: egui::Vec2 = egui::vec2(1000.0, 680.0);
pub const EDITOR_MIN_SIZE: egui::Vec2 = egui::vec2(760.0, 520.0);
pub const EDITOR_WORK_SHARE: f32 = 0.8;
pub const EDITOR_PADDING: f32 = SPACE_4;
pub const TOOLBAR_HEIGHT: f32 = CONTROL + 2.0 * EDITOR_PADDING;
pub const LIST_WIDTH: f32 = 176.0;
pub const PANEL_WIDTH: f32 = 168.0;
pub const SAVE_BUTTON_WIDTH: f32 = PANEL_WIDTH / 2.0;
/// 칸 위 작은 라벨 줄의 높이와 그 아래 간격.
pub const CAPTION_HEIGHT: f32 = SPACE_4;
pub const CAPTION_GAP: f32 = SPACE_1;
/// 미리보기 틀과 그 안의 그림 사이.
pub const PREVIEW_INSET: f32 = SPACE_2;
pub const DIALOG_PADDING: f32 = SPACE_6;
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

/// 강조 글자: Pretendard SemiBold(600).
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
        font: if OVERLAY_FONT_REGISTERED.get() == Some(&true) {
            "Pretendard"
        } else {
            "Malgun Gothic"
        },
    }
}

/// 실행 파일에 든 Pretendard를 쓴다. 맑은 고딕은 Pretendard에 없는 글자를 위해, 있을 때만 읽는다.
pub fn install(context: &egui::Context) -> anyhow::Result<()> {
    OVERLAY_FONT_REGISTERED.get_or_init(|| quickcam_win::register_font(PRETENDARD));
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    let malgun = std::path::PathBuf::from(windows).join(r"Fonts\malgun.ttf");

    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in [(REGULAR, PRETENDARD), (SEMIBOLD, PRETENDARD_SEMIBOLD)] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let mut fallback = None;
    if let Ok(bytes) = std::fs::read(malgun) {
        fonts
            .font_data
            .insert(FALLBACK.into(), Arc::new(FontData::from_owned(bytes)));
        fallback = Some(FALLBACK);
    }
    let family = |names: &[&str]| -> Vec<String> {
        names
            .iter()
            .copied()
            .chain(fallback)
            .map(Into::into)
            .collect()
    };
    for proportional in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(proportional, family(&[REGULAR]));
    }
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        family(&[SEMIBOLD, REGULAR]),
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
