//! 편집기를 실제 입력으로 몰며 잰다: 초점, Tab, Esc, 키, 선택, 편집, 재생, 창 크기.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result};
use egui::{Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use quickcam_core::project::Crop;

use super::editor_scenes::{
    LONG, PLAIN, Sample, click, click_with, close, drag_crop, enabled, frames, open, open_with,
    press, press_with, problems, project, selected, session, settle, type_delay,
};
use super::probe::{focused_label, tab_order};
use crate::editor::EditRequest;
use crate::script::{Checks, record};
use crate::theme;

pub fn operations(folder: &Path, checks: &Checks) -> Result<()> {
    let work = folder.join("editor-work");
    let size = theme::EDITOR_SIZE;
    let check = |name: &str, passed: bool, note: String| record(checks, name, passed, note);

    let mut harness = open(&work, PLAIN, size, 1.0)?;
    let focus = focused_label(&harness);
    check("14 초점: 편집기를 열었을 때", focus == "저장", focus);
    let state = (
        enabled(&harness, "되돌리기"),
        enabled(&harness, "다시 하기"),
        enabled(&harness, "앞 지우기"),
    );
    check(
        "편집: 처음에는 되돌리기, 다시 하기, 앞 지우기가 꺼짐",
        state == (false, false, false),
        format!("{state:?}"),
    );

    // Tab: 처음 초점 「저장」에서 화면 순서대로 돌고, 꺼진 단추는 건너뛴다.
    let expected = [
        "처음",
        "이전",
        "재생",
        "다음",
        "끝",
        "지우기",
        "뒤 지우기",
        "지연",
        "적용",
        "자르기",
        "저장",
    ];
    let order = tab_order(&mut harness, expected.len());
    check("15 Tab 순서: 편집기", order == expected, order.join(" → "));

    press(&mut harness, Key::Delete);
    let after = (frames(&harness), focused_label(&harness));
    check(
        "키: Delete는 지우고 초점은 「저장」에 남는다",
        after == (11, "저장".into()),
        format!("{after:?}"),
    );
    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    let undone = (frames(&harness), enabled(&harness, "다시 하기"));
    press_with(&mut harness, Modifiers::COMMAND, Key::Y);
    let redone = frames(&harness);
    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    press_with(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    let shifted = frames(&harness);
    check(
        "키: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z",
        undone == (12, true) && redone == 11 && shifted == 11,
        format!("{undone:?}, {redone}, {shifted}"),
    );

    press(&mut harness, Key::End);
    let end = selected(&harness);
    press(&mut harness, Key::ArrowUp);
    let up = selected(&harness);
    press(&mut harness, Key::Home);
    press(&mut harness, Key::ArrowDown);
    let down = selected(&harness);
    let focus = focused_label(&harness);
    check(
        "키: ↑↓, Home, End는 선택을 옮기고 초점은 그대로",
        end == [10] && up == [9] && down == [1] && focus == "저장",
        format!("{end:?} {up:?} {down:?}, 초점 `{focus}`"),
    );

    click(&mut harness, "프레임 2");
    let row = focused_label(&harness);
    click(&mut harness, "다음");
    let button = focused_label(&harness);
    check(
        "14 초점: 목록 줄이나 단추를 마우스로 누른 뒤",
        row == "저장" && button == "저장",
        format!("줄 `{row}`, 단추 `{button}`"),
    );

    click(&mut harness, "프레임 2");
    click_with(&mut harness, Modifiers::SHIFT, "프레임 5");
    let range = selected(&harness);
    click_with(&mut harness, Modifiers::COMMAND, "프레임 3");
    let toggled = selected(&harness);
    press_with(&mut harness, Modifiers::COMMAND, Key::A);
    let all = selected(&harness).len();
    let delete_off = !enabled(&harness, "지우기");
    press(&mut harness, Key::Delete);
    check(
        "선택: 누르기, Shift 범위, Ctrl 토글, Ctrl+A (모두 고르면 지우기 꺼짐)",
        range == [1, 2, 3, 4]
            && toggled == [1, 3, 4]
            && all == 11
            && delete_off
            && frames(&harness) == 11,
        format!("{range:?} {toggled:?} {all}장, 남은 {}", frames(&harness)),
    );

    click(&mut harness, "프레임 4");
    click(&mut harness, "앞 지우기");
    let before = (frames(&harness), selected(&harness));
    click(&mut harness, "프레임 5");
    click(&mut harness, "뒤 지우기");
    let behind = (frames(&harness), selected(&harness));
    check(
        "편집: 앞 지우기와 뒤 지우기",
        before == (8, vec![0]) && behind == (5, vec![4]),
        format!("{before:?} {behind:?}"),
    );

    // 숫자 칸에 쓰는 동안 편집기 키는 칸으로 간다.
    click(&mut harness, "프레임 2");
    type_delay(&mut harness, "250");
    let count = frames(&harness);
    for key in [Key::Home, Key::Delete, Key::Space] {
        press(&mut harness, key);
    }
    let kept = (
        frames(&harness) == count,
        !session(&harness).is_playing(),
        selected(&harness),
    );
    check(
        "키: 지연 칸에 쓰는 동안에는 칸으로 간다",
        kept == (true, true, vec![1]),
        format!("{kept:?}"),
    );
    type_delay(&mut harness, "250");
    press(&mut harness, Key::Enter);
    harness.run_steps(2);
    let applied = (
        session(&harness).project().frames[1].delay_ms,
        focused_label(&harness),
    );
    check(
        "14 초점: 지연을 Enter로 적용",
        applied == (250, "적용".into()),
        format!("{applied:?}"),
    );
    click(&mut harness, "프레임 1");
    click_with(&mut harness, Modifiers::SHIFT, "프레임 3");
    type_delay(&mut harness, "5");
    click(&mut harness, "적용");
    let delays: Vec<u32> = session(&harness)
        .project()
        .frames
        .iter()
        .map(|frame| frame.delay_ms)
        .collect();
    check(
        "편집: 고른 프레임 지연 바꾸기(10ms 하한)",
        delays == [10, 10, 10, 100, 100],
        format!("{delays:?}, 칸 {}", session(&harness).delay_text()),
    );

    type_delay(&mut harness, "999");
    press(&mut harness, Key::Escape);
    let left = (
        !session(&harness).is_confirming(),
        session(&harness).delay_text().to_owned(),
        focused_label(&harness),
    );
    check(
        "15 Esc: 지연 칸에서는 칸만 나가고 초점은 「저장」",
        left == (true, "10".into(), "저장".into()),
        format!("{left:?}"),
    );

    click(&mut harness, "자르기");
    let focus = focused_label(&harness);
    check("14 초점: 자르기를 시작", focus == "취소", focus);
    let apply_off = !enabled(&harness, "적용");
    press(&mut harness, Key::Delete);
    press(&mut harness, Key::Escape);
    let cancelled = (
        session(&harness).crop_draft(),
        session(&harness).is_confirming(),
        frames(&harness),
        focused_label(&harness),
    );
    check(
        "15 Esc: 자르기 중에는 취소",
        apply_off && cancelled == (None, false, 5, "자르기".into()),
        format!("{cancelled:?}"),
    );
    click(&mut harness, "자르기");
    drag_crop(&mut harness, (100.0, 80.0), (300.0, 200.0));
    let drawn = session(&harness).crop_draft().flatten();
    let focus = focused_label(&harness);
    let wanted = Crop {
        x: 100,
        y: 80,
        width: 200,
        height: 120,
    };
    check(
        "자르기: 끈 사각형이 원본 화소로 잡히고 초점은 「적용」",
        drawn == Some(wanted) && focus == "적용",
        format!("{drawn:?}, 초점 `{focus}`"),
    );
    let shown = harness.query_by_label("200×120").is_some();
    check("자르기 중 크기 표기는 가로×세로", shown, String::new());
    press(&mut harness, Key::Enter);
    harness.run_steps(2);
    let cropped = (
        session(&harness).project().output_size(),
        focused_label(&harness),
    );
    check(
        "14 초점: 자르기를 적용",
        cropped == ((200, 120), "자르기 해제".into()),
        format!("{cropped:?}"),
    );
    click(&mut harness, "자르기 해제");
    let restored = session(&harness).project().crop;
    click(&mut harness, "자르기");
    drag_crop(&mut harness, (630.0, 350.0), (900.0, 600.0));
    let corner = session(&harness).crop_draft().flatten();
    check(
        "자르기 해제, 최소 16×16과 원본 안 맞춤",
        restored.is_none()
            && corner
                == Some(Crop {
                    x: 624,
                    y: 344,
                    width: 16,
                    height: 16,
                }),
        format!("{restored:?} {corner:?}"),
    );
    click(&mut harness, "취소");
    close(harness);

    // 대화상자: 열면 「돌아가기」, Tab은 안에서만, 닫으면 연 곳으로.
    let mut harness = open(&work, PLAIN, size, 1.0)?;
    press(&mut harness, Key::Escape);
    let focus = focused_label(&harness);
    check(
        "14 초점: 버릴지 물을 때",
        session(&harness).is_confirming() && focus == "돌아가기",
        focus,
    );
    let order = tab_order(&mut harness, 3);
    check(
        "15 Tab 순서: 버리기 확인은 안에서만 돈다",
        order
            .iter()
            .all(|label| label == "돌아가기" || label == "버리기"),
        order.join(" → "),
    );
    press(&mut harness, Key::Delete);
    press(&mut harness, Key::Escape);
    let back = (
        session(&harness).is_confirming(),
        frames(&harness),
        focused_label(&harness),
    );
    check(
        "15 Esc: 버리기 확인은 돌아가기, 초점은 연 곳",
        back == (false, 12, "저장".into()),
        format!("{back:?}"),
    );
    press(&mut harness, Key::Escape);
    press(&mut harness, Key::Enter);
    let kept = !session(&harness).is_confirming() && harness.state().requests.is_empty();
    check("버리기 확인: Enter는 돌아가기", kept, String::new());
    press(&mut harness, Key::Escape);
    click(&mut harness, "버리기");
    let requests = harness.state().requests.clone();
    check(
        "버리기 확인: 버리기",
        requests == [EditRequest::Discard],
        format!("{requests:?}"),
    );
    close(harness);

    // Space는 초점 받은 단추를 누르지 않고 재생과 멈춤이다.
    let mut harness = open(&work, PLAIN, size, 1.0)?;
    press(&mut harness, Key::Space);
    let playing = session(&harness).is_playing();
    press(&mut harness, Key::Space);
    let stopped = !session(&harness).is_playing();
    let requests = harness.state().requests.len();
    check(
        "키: Space는 재생과 멈춤(초점 받은 「저장」을 누르지 않음)",
        playing && stopped && requests == 0,
        format!("재생 {playing}, 멈춤 {stopped}, 요청 {requests}"),
    );
    click(&mut harness, "저장");
    let requests = harness.state().requests.clone();
    check(
        "「저장」은 저장 창을 연다",
        requests == [EditRequest::Save],
        format!("{requests:?}"),
    );
    harness.state_mut().session.mark_saved();
    harness.state_mut().requests.clear();
    press(&mut harness, Key::Escape);
    let requests = harness.state().requests.clone();
    check(
        "저장한 그대로면 묻지 않고 닫는다",
        requests == [EditRequest::Discard],
        format!("{requests:?}"),
    );
    close(harness);

    // 지우기 단추로 1장까지: 꺼지면 초점은 「저장」.
    let mut harness = open(&work, Sample { frames: 3, ..PLAIN }, size, 1.0)?;
    click(&mut harness, "지우기");
    click(&mut harness, "지우기");
    let last = (
        frames(&harness),
        enabled(&harness, "지우기"),
        focused_label(&harness),
    );
    check(
        "14 초점: 누른 「지우기」가 꺼지면 「저장」",
        last == (1, false, "저장".into()),
        format!("{last:?}"),
    );
    close(harness);

    // 재생은 편집한 지연대로 간다: 첫 장 1초, 나머지 0.1초.
    let _ = fs::remove_dir_all(&work);
    let mut slow = project(&work, PLAIN)?;
    slow.frames[0].delay_ms = 1000;
    let mut harness = open_with(work.clone(), slow, size, 1.0);
    press(&mut harness, Key::Space);
    thread::sleep(Duration::from_millis(400));
    harness.run_steps(2);
    let early = session(&harness).cursor();
    thread::sleep(Duration::from_millis(900));
    harness.run_steps(2);
    let later = session(&harness).cursor();
    thread::sleep(Duration::from_millis(1500));
    harness.run_steps(3);
    let finished = (session(&harness).cursor(), session(&harness).is_playing());
    check(
        "재생: 편집한 지연대로 넘기고 끝에서 멈춘다",
        early == 0 && (2..=8).contains(&later) && finished == (11, false),
        format!("0.4초 {early}, 1.3초 {later}, 끝 {finished:?}"),
    );
    for (label, wanted) in [("처음", 0), ("다음", 1), ("끝", 11), ("이전", 10)] {
        click(&mut harness, label);
        let cursor = session(&harness).cursor();
        check(
            &format!("재생 줄: {label}"),
            cursor == wanted,
            format!("{cursor}"),
        );
    }
    close(harness);

    range_keys(&work, checks)?;
    resize(&work, checks)?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// Shift+↑↓, Shift+Home, Shift+End는 범위의 시작에서 넓히고 줄인다.
fn range_keys(work: &Path, checks: &Checks) -> Result<()> {
    let mut harness = open(work, PLAIN, theme::EDITOR_SIZE, 1.0)?;
    click(&mut harness, "프레임 4");
    let mut seen = Vec::new();
    for key in [
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::ArrowUp,
        Key::ArrowUp,
        Key::Home,
        Key::End,
    ] {
        press_with(&mut harness, Modifiers::SHIFT, key);
        let range = selected(&harness);
        let ends = (range.first().copied(), range.last().copied(), range.len());
        seen.push((ends, session(&harness).cursor()));
    }
    let span = |first: usize, last: usize, cursor: usize| {
        ((Some(first), Some(last), last - first + 1), cursor)
    };
    let wanted = [
        span(3, 4, 4),
        span(3, 5, 5),
        span(3, 4, 4),
        span(3, 3, 3),
        span(2, 3, 2),
        span(0, 3, 0),
        span(3, 11, 11),
    ];
    record(
        checks,
        "키: Shift+↑↓, Shift+Home, Shift+End로 범위 고르기",
        seen == wanted && focused_label(&harness) == "저장",
        format!("{seen:?}"),
    );
    close(harness);
    Ok(())
}

/// 18: 창 크기를 바꿔도 선택, 스크롤 위치, 쓰던 글이 남고 배치가 다시 선다.
fn resize(work: &Path, checks: &Checks) -> Result<()> {
    let mut harness = open(work, LONG, theme::EDITOR_SIZE, 1.0)?;
    for _ in 0..300 {
        harness.key_press(Key::ArrowDown);
    }
    harness.run_steps(4);
    type_delay(&mut harness, "1234");
    let before = (
        selected(&harness),
        session(&harness).delay_text().to_owned(),
        focused_label(&harness),
    );
    let offset = session(&harness).list_offset();
    let row = harness.get_by_label("프레임 301").rect();
    // 목록 가장자리의 흐림(20px) 안쪽에 온전히 보인다. 반 화소는 반올림 몫이다.
    let fade = 19.5;
    let inside = theme::TOOLBAR_HEIGHT + fade..=theme::EDITOR_SIZE.y - theme::SPACE_4 - fade;
    record(
        checks,
        "긴 목록: 키로 옮긴 프레임이 흐림 밖에 온전히 보인다",
        inside.contains(&row.top()) && inside.contains(&row.bottom()),
        format!("{row:?}"),
    );
    for size in [
        theme::EDITOR_MIN_SIZE,
        vec2(1600.0, 1000.0),
        theme::EDITOR_SIZE,
    ] {
        harness.set_size(size);
        settle(&mut harness);
        let after = (
            selected(&harness),
            session(&harness).delay_text().to_owned(),
            focused_label(&harness),
        );
        let found = problems(&harness, size);
        let save = harness.get_by_label("저장").rect();
        let right = size.x - theme::SPACE_4;
        let scrolled = session(&harness).list_offset();
        record(
            checks,
            &format!("18 창 크기 {}×{}", size.x, size.y),
            after == before
                && found.is_empty()
                && (save.right() - right).abs() <= 1.0
                && (scrolled - offset).abs() <= 1.0,
            format!(
                "선택 {:?}, 칸 {}, 목록 {offset}→{scrolled}, 「저장」 오른쪽 {} (기대 {right}) {}",
                after.0,
                after.1,
                save.right(),
                found.join("; ")
            ),
        );
    }
    press(&mut harness, Key::Escape);
    press(&mut harness, Key::Escape);
    harness.set_size(theme::EDITOR_MIN_SIZE);
    settle(&mut harness);
    let dialog = harness.get_by_label("저장하지 않고 버릴까요?").rect();
    let off = (dialog.center().x - theme::EDITOR_MIN_SIZE.x / 2.0).abs();
    let keep = harness.query_by_label("돌아가기").context("대화상자")?;
    record(
        checks,
        "18 버리기 확인을 연 채 창 크기 바꾸기",
        keep.rect().right() < theme::EDITOR_MIN_SIZE.x && off < theme::DIALOG_WIDTH / 2.0,
        format!("{dialog:?}"),
    );
    close(harness);
    Ok(())
}
