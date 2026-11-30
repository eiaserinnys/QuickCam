//! Win32 녹화 틀과 고르기 덮개를 실제로 띄워 마우스와 키 입력을 넣고 화면을 찍는다.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use quickcam_win::frame::{FrameEvent, RecordFrame};
use quickcam_win::overlay::{self, PickMode, Picked};
use quickcam_win::{Recorder, Rect, Target, input, screen};

use crate::script::{Checks, record, shot};
use crate::theme;

fn pause(milliseconds: u64) {
    thread::sleep(Duration::from_millis(milliseconds));
}

/// 왼쪽 단추를 누른 채 `from`에서 `to`까지 옮긴다. `held`는 놓기 전에 부른다.
fn drag(from: (i32, i32), to: (i32, i32), held: impl FnOnce()) {
    input::move_cursor(from.0, from.1);
    pause(150);
    input::left_button(true);
    pause(150);
    for step in 1..=8 {
        input::move_cursor(
            from.0 + (to.0 - from.0) * step / 8,
            from.1 + (to.1 - from.1) * step / 8,
        );
        pause(30);
    }
    pause(300);
    held();
    input::left_button(false);
    pause(300);
}

fn last_change(events: &mpsc::Receiver<FrameEvent>) -> Option<Rect> {
    events
        .try_iter()
        .filter_map(|event| match event {
            FrameEvent::Changed(rect) => Some(rect),
            FrameEvent::TargetClosed => None,
        })
        .last()
}

pub fn frame_operations(folder: &Path, checks: &Checks) -> Result<()> {
    let monitor = screen::primary_monitor()?;
    let region = Rect {
        x: monitor.rect.x + 200,
        y: monitor.rect.y + 160,
        width: 400,
        height: 300,
    };
    let style = theme::frame_style();
    let thickness = (style.thickness as f32 * monitor.scale).round() as i32;
    let (send, events) = mpsc::channel();
    let frame = RecordFrame::spawn(style, Target::Region(region), move |event| {
        let _ = send.send(event);
    })?;
    let around = Rect {
        x: region.x - 80,
        y: region.y - 80,
        width: region.width + 240,
        height: region.height + 200,
    };
    let accent_at = |bitmap: &screen::Bitmap, color: [u8; 3]| {
        // 위쪽 변의 4분의 1 지점은 손잡이가 아니다.
        let pixel = bitmap.pixel(
            region.x - around.x + region.width / 4,
            region.y - around.y - thickness / 2,
        );
        pixel.iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 6)
    };

    pause(500);
    let excluded = screen::capture_screen(around)?;
    record(
        checks,
        "녹화 틀은 화면 찍기에서 빠진다",
        !accent_at(&excluded, style.color),
        "",
    );
    frame.set_excluded(false);
    pause(500);
    let shown = shot(around, &folder.join("frame.png"))?;
    record(
        checks,
        "녹화 틀이 보인다",
        accent_at(&shown, style.color),
        "",
    );

    let center = (region.x + region.width / 2, region.y + region.height / 2);
    record(
        checks,
        "틀 안쪽 클릭은 아래 창으로 간다",
        screen::window_at(center.0, center.1) != Some(frame.hwnd()),
        "",
    );

    let top = (region.x + region.width / 4, region.y - thickness / 2);
    drag(top, (top.0 + 40, top.1 + 30), || {});
    let moved = last_change(&events);
    let expected = Rect {
        x: region.x + 40,
        y: region.y + 30,
        ..region
    };
    record(
        checks,
        "틀 가장자리를 끌어 옮기기",
        moved == Some(expected),
        format!("{moved:?}"),
    );

    let corner = (
        expected.right() + thickness / 2,
        expected.bottom() + thickness / 2,
    );
    drag(corner, (corner.0 + 50, corner.1 + 20), || {});
    let resized = last_change(&events);
    let wanted = Rect {
        width: expected.width + 50,
        height: expected.height + 20,
        ..expected
    };
    record(
        checks,
        "틀 모서리를 끌어 크기 바꾸기",
        resized == Some(wanted),
        format!("{resized:?}"),
    );

    frame.set_locked(true);
    pause(300);
    let top = (wanted.x + wanted.width / 4, wanted.y - thickness / 2);
    drag(top, (top.0 + 40, top.1 + 30), || {});
    let locked = last_change(&events);
    record(
        checks,
        "녹화 중에는 틀이 옮겨지지 않는다",
        locked.is_none(),
        format!("{locked:?}"),
    );

    frame.set_target(Target::Region(region));
    frame.set_paused(true);
    pause(500);
    let paused = shot(around, &folder.join("frame-paused.png"))?;
    record(
        checks,
        "일시정지한 틀은 색이 다르다",
        accent_at(&paused, style.paused_color),
        "",
    );
    Ok(())
}

fn start_pick(mode: PickMode) -> mpsc::Receiver<Result<Picked>> {
    let (send, receive) = mpsc::channel();
    let style = theme::overlay_style();
    thread::spawn(move || {
        let _ = send.send(overlay::pick(mode, style));
    });
    pause(1500);
    receive
}

fn picked(receive: &mpsc::Receiver<Result<Picked>>) -> String {
    match receive.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(picked)) => format!("{picked:?}"),
        Ok(Err(error)) => format!("{error:#}"),
        Err(_) => "고르기가 끝나지 않았습니다".into(),
    }
}

pub fn overlay_operations(folder: &Path, checks: &Checks) -> Result<()> {
    let monitor = screen::primary_monitor()?;
    let from = (monitor.rect.x + 200, monitor.rect.y + 150);
    let to = (from.0 + 420, from.1 + 280);

    let receive = start_pick(PickMode::Region);
    let mut picture = Ok(());
    drag(from, to, || {
        picture = shot(monitor.rect, &folder.join("overlay-region.png")).map(drop);
    });
    picture?;
    let result = picked(&receive);
    let expected = format!(
        "{:?}",
        Picked::Region(Rect {
            x: from.0,
            y: from.1,
            width: 420,
            height: 280,
        })
    );
    record(checks, "끌어서 영역 고르기", result == expected, result);

    let receive = start_pick(PickMode::Region);
    // 누르기만 하면 고르지 않고, 덮개가 키 입력을 받게 된다.
    drag(from, from, || {});
    input::press_key(input::ESCAPE);
    let result = picked(&receive);
    record(
        checks,
        "15 Esc: 고르기 덮개",
        result == format!("{:?}", Picked::Cancelled),
        result,
    );

    let mut notepad = Command::new("notepad.exe")
        .spawn()
        .context("메모장을 띄우지 못했습니다")?;
    let outcome = pick_window(folder, checks, monitor.rect);
    let _ = notepad.kill();
    let _ = notepad.wait();
    outcome
}

fn pick_window(folder: &Path, checks: &Checks, screen_rect: Rect) -> Result<()> {
    let started = Instant::now();
    let window = loop {
        let found = screen::pickable_windows()
            .into_iter()
            .find(|window| window.title.contains("Notepad") || window.title.contains("메모장"));
        if let Some(window) = found {
            break window;
        }
        if started.elapsed() > Duration::from_secs(20) {
            bail!("메모장 창을 찾지 못했습니다");
        }
        pause(200);
    };
    screen::place_window(
        window.hwnd,
        Rect {
            x: screen_rect.x + 180,
            y: screen_rect.y + 140,
            width: 560,
            height: 380,
        },
    );
    // 긴 창 제목이 말줄임으로 줄어드는지 본다.
    screen::set_window_title(window.hwnd, &"아주 긴 창 제목 ".repeat(20));
    pause(1000);
    let rect = screen::window_rect(window.hwnd).context("메모장 크기를 읽지 못했습니다")?;
    let center = (rect.x + rect.width / 2, rect.y + rect.height / 2);

    let receive = start_pick(PickMode::Window);
    input::move_cursor(center.0 - 10, center.1);
    pause(200);
    input::move_cursor(center.0, center.1);
    pause(500);
    shot(screen_rect, &folder.join("overlay-window.png"))?;
    input::left_button(true);
    input::left_button(false);
    let result = picked(&receive);
    record(
        checks,
        "창 눌러 고르기",
        result == format!("{:?}", Picked::Window(window.hwnd)),
        result,
    );
    record_window(folder, checks, window.hwnd, rect)
}

/// 창 하나를 녹화해 크기와 첫 그림을 확인한다.
fn record_window(folder: &Path, checks: &Checks, window: isize, rect: Rect) -> Result<()> {
    let work = folder.join("window-project");
    let recorder = Recorder::start(Target::Window(window), 10, false, &work)?;
    pause(1500);
    let project = recorder.stop()?.project;
    let rgb = project.read_frame(&work, 0)?;
    image::save_buffer(
        folder.join("window-recording.png"),
        &rgb,
        project.width,
        project.height,
        image::ExtendedColorType::Rgb8,
    )?;
    let size = (project.width as i32, project.height as i32);
    let drawn = rgb.iter().any(|&value| value > 200);
    record(
        checks,
        "창 녹화",
        size == (rect.width, rect.height) && drawn,
        format!("{size:?}, 프레임 {}장", project.frames.len()),
    );
    fs::remove_dir_all(work)?;
    Ok(())
}
