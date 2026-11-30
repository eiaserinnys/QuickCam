//! 화면 다듬기 설계(0.3.0)의 배치를 화소와 요소 자리로 잰다: 글 가운데, 간격, 같은 폭,
//! 막대 모서리, 상태가 바뀌어도 움직이지 않는 자리, 이동 커서.
//! 기대 값은 설계서의 숫자를 그대로 적는다.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result};
use egui::accesskit::Role;
use egui::{CursorIcon, Pos2, Rect, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use image::RgbaImage;

use super::editor_scenes::{self, PLAIN, click, drag_crop, settle};
use super::egui_screens::{MARGIN, Scene, State, bar_model, harness, save_model};
use super::pixels::{differs, ink_middle, ink_rows, painted_runs, pixels, sample, strongest};
use crate::bar::BarMode;
use crate::save_view::Stage;
use crate::script::{Checks, record};
use crate::theme;

type Screen = Harness<'static, State>;

fn bar(mode: BarMode, scale: f32) -> Screen {
    harness(Scene::Bar(bar_model(mode), Vec::new()), scale)
}

fn save(stage: Stage, confirm: bool, scale: f32) -> Screen {
    let mut model = save_model(stage);
    model.confirm_discard = confirm;
    harness(Scene::Save(model, Vec::new()), scale)
}

fn recording(seconds: u64) -> BarMode {
    BarMode::Recording {
        elapsed: Duration::from_secs(seconds),
        paused: false,
    }
}

fn node(screen: &Screen, label: &str) -> Rect {
    screen.get_by_label(label).rect()
}

fn rows_of(middle: f32, from: f32, to: f32) -> Rect {
    Rect::from_min_max(pos2(from, middle - 14.0), pos2(to, middle + 14.0))
}

/// 글 획의 위아래 가운데와 상자 가운데의 차이(px). +는 아래.
fn text_offset(image: &RgbaImage, area: Rect, behind: Pos2, scale: f32) -> Option<f32> {
    let behind = sample(image, behind, scale);
    let ink = ink_middle(image, area, behind, 40, scale)?;
    Some(ink - area.center().y * scale)
}

/// 「ms」는 올림 획이 없는 글자라 줄 상자 가운데에 놓으면 100% 화소에서 1.5px 낮다.
const X_HEIGHT_ONLY: f32 = 1.5;

fn centered(checks: &Checks, name: &str, offsets: &[(&str, Option<f32>)], scale: f32) {
    let allowed = |label: &str| {
        if label == "ms" {
            scale.max(X_HEIGHT_ONLY)
        } else {
            scale
        }
    };
    let passed = offsets
        .iter()
        .all(|(label, offset)| offset.is_some_and(|offset| offset.abs() <= allowed(label)));
    record(
        checks,
        &format!("설계 1 글 가운데: {name} {scale}"),
        passed,
        format!("{offsets:?} (기준 {scale}px, 「ms」는 {}px)", allowed("ms")),
    );
}

fn text_centers(checks: &Checks, scale: f32) -> Result<()> {
    let mut ready = bar(BarMode::Ready, scale);
    let image = ready.render().map_err(anyhow::Error::msg)?;
    let row = node(&ready, "녹화").center().y;
    let region = node(&ready, "영역").shrink2(egui::vec2(6.0, 2.0));
    let width = node(&ready, "가로");
    let audio = node(&ready, "PC 소리");
    let offsets = [
        (
            "영역",
            text_offset(&image, region, region.left_center(), scale),
        ),
        (
            "960",
            text_offset(
                &image,
                rows_of(row, width.left() + 4.0, width.right() - 4.0),
                pos2(width.left() + 2.0, row),
                scale,
            ),
        ),
        (
            "PC 소리",
            text_offset(
                &image,
                rows_of(row, audio.left() + 44.0, audio.right() - 4.0),
                pos2(audio.right() - 4.0, row),
                scale,
            ),
        ),
    ];
    centered(checks, "조작 막대", &offsets, scale);

    let mut form = save(Stage::Ready, false, scale);
    let image = form.render().map_err(anyhow::Error::msg)?;
    let row = node(&form, "MP4").center().y;
    // 라벨 칸은 왼쪽 여백 24부터 80이다.
    let label = rows_of(row, MARGIN + 24.0, MARGIN + 104.0);
    let offsets = [(
        "형식",
        text_offset(&image, label, pos2(MARGIN + 96.0, row), scale),
    )];
    centered(checks, "저장 창", &offsets, scale);
    Ok(())
}

fn editor_text_centers(work: &Path, checks: &Checks, scale: f32) -> Result<()> {
    let mut editor = editor_scenes::open(work, PLAIN, theme::EDITOR_SIZE, scale)?;
    editor.remove_cursor();
    settle(&mut editor);
    let image = editor.render().map_err(anyhow::Error::msg)?;
    let field = editor.get_by_role_and_label(Role::TextInput, "지연").rect();
    let apply = editor.get_by_label("적용").rect();
    let play = editor.get_by_label("재생").rect();
    let last = editor.get_by_label("끝").rect();
    let panel = editor.get_by_label("지우기").rect();
    let unit = rows_of(apply.center().y, field.right() + 2.0, apply.left() - 2.0);
    // 재생 시간은 마지막 재생 단추와 오른쪽 패널 사이에 있다.
    let time = rows_of(play.center().y, last.right() + 8.0, panel.left() - 8.0);
    let offsets = [
        ("ms", text_offset(&image, unit, unit.left_center(), scale)),
        (
            "재생 시간",
            text_offset(&image, time, time.left_center(), scale),
        ),
    ];
    centered(checks, "편집기", &offsets, scale);
    editor_scenes::close(editor);
    Ok(())
}

fn bar_gaps(checks: &Checks, scale: f32) -> Result<()> {
    let mut ready = bar(BarMode::Ready, scale);
    let image = ready.render().map_err(anyhow::Error::msg)?;
    let size = ready.state().size;
    let record_button = node(&ready, "녹화");
    let close = node(&ready, "닫기");
    let row = record_button.center().y;
    // 둥근 끝을 피해 안쪽만 본다.
    let inside = Rect::from_min_max(
        pos2(MARGIN + 10.0, row - 16.0),
        pos2(MARGIN + size.x - 10.0, row + 16.0),
    );
    let runs = painted_runs(&image, inside, scale);
    // 폭 30 이상은 바탕이 있는 상자다: 영역/창, 가로, 세로, fps, PC 소리, 녹화.
    let boxes: Vec<usize> = (0..runs.len())
        .filter(|&i| (runs[i].1 - runs[i].0) as f32 >= 30.0 * scale)
        .collect();
    let gap = |left: usize, right: usize| (runs[right].0 - runs[left].1) as f32 / scale;
    let measured = (boxes.len() == 6).then(|| {
        [
            ("영역/창과 가로", gap(boxes[0], boxes[1]), 12.0),
            ("세로와 fps", gap(boxes[2], boxes[3]), 12.0),
            ("fps 글과 PC 소리", gap(boxes[4] - 1, boxes[4]), 12.0),
            ("PC 소리와 녹화", gap(boxes[4], boxes[5]), 12.0),
            ("녹화와 닫기", close.left() - record_button.right(), 4.0),
        ]
    });
    // 글 둘레의 빈 화소(옆 여백)만큼은 더 벌어져 보인다.
    let passed = measured.is_some_and(|gaps| {
        gaps.iter()
            .all(|(_, found, wanted)| (found - wanted).abs() <= 1.0)
    });
    record(
        checks,
        &format!("설계 2 막대 간격: {scale}"),
        passed,
        format!("상자 {}개, {measured:?}", boxes.len()),
    );
    Ok(())
}

fn segment_widths(checks: &Checks, scale: f32) {
    let ready = bar(BarMode::Ready, scale);
    let widths = |labels: &[&str]| -> Vec<f32> {
        labels
            .iter()
            .map(|label| node(&ready, label).width())
            .collect()
    };
    let target = widths(&["영역", "창"]);
    let fps = widths(&["10", "15", "20", "30", "60"]);
    let same = |widths: &[f32]| widths.iter().all(|&width| (width - widths[0]).abs() < 0.01);
    record(
        checks,
        &format!("설계 3 세그먼트 같은 폭: {scale}"),
        same(&target) && same(&fps),
        format!("영역/창 {target:?}, fps {fps:?}"),
    );
}

/// 막대 왼쪽 끝에서 테두리가 시작하는 자리까지(pt). 덮인 정도로 화소 안까지 잰다.
fn corner_inset(image: &RgbaImage, row: f32, scale: f32) -> f32 {
    let backdrop = f32::from(0x8a_u8);
    let border = f32::from(theme::BORDER.r());
    let y = (row * scale) as u32;
    let mut inset = 0.0;
    for x in (MARGIN * scale) as u32..image.width() {
        let value = f32::from(image.get_pixel(x, y).0[0]);
        let covered = ((value - backdrop) / (border - backdrop)).clamp(0.0, 1.0);
        if covered >= 0.98 {
            break;
        }
        inset += 1.0 - covered;
    }
    inset / scale
}

fn bar_corner(checks: &Checks, scale: f32) -> Result<()> {
    let mut ready = bar(BarMode::Ready, scale);
    let image = ready.render().map_err(anyhow::Error::msg)?;
    let middle = MARGIN + ready.state().size.y / 2.0;
    let insets = [-14.0, 14.0].map(|away| corner_inset(&image, middle + away, scale));
    record(
        checks,
        &format!("설계 4 막대 모서리: {scale}"),
        insets.iter().all(|inset| (inset - 3.6).abs() <= 0.7),
        format!("가운데에서 위아래 14인 줄의 들어간 길이 {insets:?} (기준 3.6±0.7)"),
    );
    Ok(())
}

fn crop_panel(work: &Path, checks: &Checks, scale: f32) -> Result<()> {
    let mut editor = editor_scenes::open(work, PLAIN, theme::EDITOR_SIZE, scale)?;
    click(&mut editor, "자르기");
    let hint = editor.get_by_label("적용").rect().top();
    drag_crop(&mut editor, (100.0, 80.0), (420.0, 260.0));
    let chosen = editor.get_by_label("적용").rect().top();
    let drawn = editor.state().session.crop_draft().flatten().is_some();
    record(
        checks,
        &format!("설계 5 자르기 패널의 「적용」 자리: {scale}"),
        drawn && (hint - chosen).abs() < 0.01,
        format!("안내일 때 {hint}, 크기일 때 {chosen}, 골랐음 {drawn}"),
    );
    editor_scenes::close(editor);
    Ok(())
}

fn save_status(checks: &Checks, scale: f32) -> Result<()> {
    let failed = || Stage::Failed("까닭".into());
    let stages = [
        ("저장 중", Stage::Saving(0.42), false, "저장 중 42%"),
        (
            "저장함",
            Stage::Saved("a.mp4".into()),
            false,
            "저장했습니다",
        ),
        ("실패", failed(), false, "저장하지 못했습니다"),
        (
            "큰 크기",
            Stage::Failed(quickcam_win::mp4::TOO_LARGE.into()),
            false,
            "저장하지 못했습니다",
        ),
        ("버리기 확인", Stage::Ready, true, "저장하지 않고 버릴까요?"),
    ];
    // 다섯 글의 첫 글자 「저」가 그려진 첫 줄과 끝 줄(창 안 px). 글 색이 달라 가장 진한 화소에
    // 견주어 가장자리를 가른다.
    let mut rows = Vec::new();
    for (when, stage, confirm, text) in stages {
        let mut form = save(stage, confirm, scale);
        let image = form.render().map_err(anyhow::Error::msg)?;
        let found = form.query_by_label(text).and_then(|label| {
            let at = label.rect();
            let glyph =
                rows_of(at.center().y, at.left(), at.left() + 12.0).shrink2(egui::vec2(0.0, 2.0));
            let behind = sample(&image, pos2(at.left() - 6.0, at.center().y), scale);
            let margin = (MARGIN * scale) as u32;
            let strongest = strongest(&image, glyph, behind, scale);
            ink_rows(&image, glyph, behind, strongest / 6, scale)
                .map(|(first, last)| (first - margin, last - margin))
        });
        rows.push((when, found));
    }
    let first = rows[0].1;
    record(
        checks,
        &format!("설계 6 저장 창 상태 줄: {scale}"),
        first.is_some() && rows.iter().all(|(_, found)| *found == first),
        format!("{rows:?}"),
    );

    // 진행 막대는 다른 단계의 단추 줄 가운데에 있다.
    let saved = save(Stage::Saved("a.mp4".into()), false, scale);
    let button = node(&saved, "폴더 열기").center().y;
    let mut saving = save(Stage::Saving(0.42), false, scale);
    let image = saving.render().map_err(anyhow::Error::msg)?;
    let [r, g, b, _] = theme::ACCENT.to_array();
    let column = (MARGIN + 24.0 + 40.0) * scale;
    let rows: Vec<u32> = (0..image.height())
        .filter(|&y| differs(image.get_pixel(column as u32, y).0, [r, g, b, 255]) <= 8)
        .collect();
    let progress = rows
        .first()
        .zip(rows.last())
        .map(|(&top, &bottom)| (top + bottom + 1) as f32 / 2.0 / scale);
    record(
        checks,
        &format!("설계 6 진행 막대와 단추 줄 가운데: {scale}"),
        progress.is_some_and(|progress| (progress - button).abs() <= 0.5),
        format!("진행 막대 {progress:?}, 단추 {button}"),
    );
    Ok(())
}

/// 구간 안에서 진한 획이 있는 세로줄 묶음(px). 옅은 가장자리가 옆 글자와 잇지 않게 한다.
fn glyph_runs(image: &RgbaImage, area: Rect, scale: f32) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in pixels(area.left(), area.right(), scale) {
        if !pixels(area.top(), area.bottom(), scale).any(|y| dark(image, x, y)) {
            continue;
        }
        match runs.last_mut() {
            Some((_, end)) if x == *end => *end = x + 1,
            _ => runs.push((x, x + 1)),
        }
    }
    runs
}

fn dark(image: &RgbaImage, x: u32, y: u32) -> bool {
    differs(image.get_pixel(x, y).0, [255; 4]) > 100
}

/// 콜론은 좁고 위아래 두 점인 묶음이다.
fn colon(image: &RgbaImage, area: Rect, scale: f32) -> Option<f32> {
    glyph_runs(image, area, scale)
        .into_iter()
        .filter(|(left, right)| ((right - left) as f32) <= 5.0 * scale)
        .find(|&(left, right)| {
            let painted: Vec<bool> = pixels(area.top(), area.bottom(), scale)
                .map(|y| (left..right).any(|x| dark(image, x, y)))
                .collect();
            let dots = painted
                .windows(2)
                .filter(|pair| !pair[0] && pair[1])
                .count();
            dots == 2
        })
        .map(|(left, right)| (left + right) as f32 / 2.0)
}

/// 시계의 콜론 자리(px), 「일시정지」 왼쪽 끝, 시계 글 끝에서 단추까지(pt).
fn clock_places(seconds: u64, scale: f32) -> Result<(Option<f32>, f32, Option<f32>)> {
    let mut screen = bar(recording(seconds), scale);
    let image = screen.render().map_err(anyhow::Error::msg)?;
    let pause = node(&screen, "일시정지");
    // 점(바깥에서 13부터 12) 다음부터 단추 앞까지.
    let area = Rect::from_min_max(
        pos2(MARGIN + 27.0, pause.top() + 4.0),
        pos2(pause.left() - 2.0, pause.bottom() - 4.0),
    );
    let gap = glyph_runs(&image, area, scale)
        .last()
        .map(|&(_, right)| pause.left() - right as f32 / scale);
    Ok((colon(&image, area, scale), pause.left(), gap))
}

fn clock(checks: &Checks, scale: f32) -> Result<()> {
    let mut passed = true;
    let mut found = Vec::new();
    // 뒤 두 자리만 다른 쌍과, 콜론 앞 숫자까지 다른 쌍.
    for pair in [[11, 44], [11 * 60 + 11, 44 * 60 + 44]] {
        let [first, second] = [clock_places(pair[0], scale)?, clock_places(pair[1], scale)?];
        passed &= first.0.is_some() && (first.0, first.1) == (second.0, second.1);
        // 글 끝과 단추 사이는 12에 마지막 숫자의 옆 여백을 더한 만큼이다.
        passed &= second.2.is_some_and(|gap| (11.0..=15.0).contains(&gap));
        found.push((pair, first, second));
    }
    record(
        checks,
        &format!("설계 7 시계가 바뀌어도 자리가 같고 단추가 바로 뒤에 있다: {scale}"),
        passed,
        format!("(초, (콜론 px, 일시정지 왼쪽, 글 끝에서 단추까지)) {found:?}"),
    );
    Ok(())
}

fn cursor_at(screen: &mut Screen, at: Pos2) -> CursorIcon {
    screen.hover_at(at);
    screen.run_steps(3);
    screen.output().platform_output.cursor_icon
}

fn cursors(checks: &Checks) {
    let mut ready = bar(BarMode::Ready, 1.0);
    let row = node(&ready, "녹화").center().y;
    let width = node(&ready, "가로");
    let height = node(&ready, "세로");
    let last_fps = node(&ready, "60");
    let mut points = vec![
        ("빈 곳", pos2(MARGIN + 6.0, row), CursorIcon::Move),
        (
            "×",
            pos2((width.right() + height.left()) / 2.0, row),
            CursorIcon::Move,
        ),
        // fps 틀 안 4, 간격 4, 「fps」 폭의 절반.
        ("fps", pos2(last_fps.right() + 17.0, row), CursorIcon::Move),
        ("숫자 칸", width.center(), CursorIcon::Text),
    ];
    for label in ["영역", "30", "PC 소리", "녹화", "닫기"] {
        points.push((label, node(&ready, label).center(), CursorIcon::Default));
    }
    let mut wrong: Vec<String> = points
        .into_iter()
        .filter_map(|(name, at, wanted)| {
            let found = cursor_at(&mut ready, at);
            (found != wanted).then(|| format!("{name} {found:?} (기대 {wanted:?})"))
        })
        .collect();

    // 녹화 중과 창 녹화에서는 어디에도 이동 커서가 없다.
    let mut window = bar_model(BarMode::Ready);
    window.window_target = true;
    window.movable = false;
    for (name, mut screen) in [
        ("녹화 중", bar(recording(12), 1.0)),
        ("창 녹화", harness(Scene::Bar(window, Vec::new()), 1.0)),
    ] {
        let size = screen.state().size;
        let row = MARGIN + size.y / 2.0;
        for x in (0..size.x as u32).step_by(6) {
            if cursor_at(&mut screen, pos2(MARGIN + x as f32, row)) == CursorIcon::Move {
                wrong.push(format!("{name} x={x}에 Move"));
            }
        }
    }
    record(
        checks,
        "설계 9 막대의 커서",
        wrong.is_empty(),
        wrong.join("; "),
    );
}

pub fn checks(folder: &Path, checks: &Checks) -> Result<()> {
    let work = folder.join("editor-work");
    for scale in [1.0, 1.5] {
        text_centers(checks, scale)?;
        editor_text_centers(&work, checks, scale)?;
        bar_gaps(checks, scale).context("막대 간격")?;
        segment_widths(checks, scale);
        bar_corner(checks, scale)?;
        crop_panel(&work, checks, scale)?;
        save_status(checks, scale)?;
        clock(checks, scale)?;
    }
    cursors(checks);
    Ok(())
}
