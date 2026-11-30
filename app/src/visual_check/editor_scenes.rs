//! 편집기를 만든 프로젝트로 egui_kittest에 띄워 상태별로 남긴다. 조작은 `editor_operations`가 잰다.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use quickcam_core::project::{Project, ProjectWriter};

use super::editor_pixels;
use super::probe::{file_name, layout_problems};
use crate::editor::{EditRequest, EditSession};
use crate::script::{Checks, record};
use crate::theme;

pub(super) struct State {
    pub(super) session: EditSession,
    pub(super) requests: Vec<EditRequest>,
}

pub(super) type Editor = Harness<'static, State>;

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub(super) frames: usize,
    pub(super) size: (u32, u32),
    pub(super) delay_ms: u32,
}

pub(super) const PLAIN: Sample = Sample {
    frames: 12,
    size: (640, 360),
    delay_ms: 100,
};
pub(super) const LONG: Sample = Sample {
    frames: 1000,
    size: (160, 90),
    delay_ms: 60_000,
};
pub(super) const LARGE: Sample = Sample {
    frames: 3,
    size: (3840, 2160),
    delay_ms: 60_000,
};
pub(super) const SINGLE: Sample = Sample {
    frames: 1,
    size: (640, 360),
    delay_ms: 100,
};

/// 1000×680 창에서 640×360 그림이 놓이는 자리와 배율. 끌기 좌표를 원본 화소로 맞춰 본다.
const IMAGE_ORIGIN: Pos2 = pos2(216.0, 178.0);
const IMAGE_SCALE: f32 = 0.9;

/// 화면 녹화처럼 창 모양에 프레임마다 옮겨 가는 칸이 있는 그림.
fn picture_of(sample: Sample, index: usize) -> Vec<u8> {
    let (width, height) = sample.size;
    let (unit_x, unit_y) = (width / 16, height / 9);
    // 이웃한 프레임이 같으면 하나로 합쳐지므로 칸은 늘 자리를 옮긴다.
    let step = 4 + index as u32 % 10;
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            if y < unit_y {
                [0x2b, 0x2f, 0x38]
            } else if x < 4 * unit_x {
                [0x3d, 0x59, 0x80]
            } else if (step..step + 3).contains(&(x / unit_x)) && (3..6).contains(&(y / unit_y)) {
                [0xe0, 0x8a, 0x1e]
            } else if (y / unit_y) % 2 == 0 {
                [0xc9, 0xd1, 0xdc]
            } else {
                [0xf4, 0xf5, 0xf7]
            }
        })
        .collect()
}

pub(super) fn project(dir: &Path, sample: Sample) -> Result<Project> {
    let (width, height) = sample.size;
    let mut writer = ProjectWriter::create(dir, width, height, 10)?;
    for index in 0..sample.frames {
        writer.add_frame(index as u64 * 100_000, &picture_of(sample, index))?;
    }
    let mut project = writer.finish(sample.frames as u64 * 100_000, None)?;
    for frame in &mut project.frames {
        frame.delay_ms = sample.delay_ms;
    }
    Ok(project)
}

pub(super) fn open_with(dir: PathBuf, project: Project, size: Vec2, scale: f32) -> Editor {
    let session = EditSession::new(egui::Context::default(), dir, project, false);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .with_theme(egui::Theme::Light)
        .with_context_setup(|context| theme::install(context).expect("fonts"))
        .wgpu()
        .build_ui_state(
            |ui, state: &mut State| state.requests.extend(state.session.ui(ui)),
            State {
                session,
                requests: Vec::new(),
            },
        );
    settle(&mut harness);
    harness
}

pub(super) fn open(work: &Path, sample: Sample, size: Vec2, scale: f32) -> Result<Editor> {
    let _ = fs::remove_dir_all(work);
    let project = project(work, sample)?;
    Ok(open_with(work.to_owned(), project, size, scale))
}

pub(super) fn close(harness: Editor) {
    harness.into_state().session.discard();
}

/// 뒤 스레드의 그림이 들어올 때까지 몇 번 더 그린다.
pub(super) fn settle(harness: &mut Editor) {
    for _ in 0..12 {
        thread::sleep(Duration::from_millis(15));
        harness.step();
    }
}

pub(super) fn press(harness: &mut Editor, key: Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

pub(super) fn press_with(harness: &mut Editor, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(3);
}

pub(super) fn click(harness: &mut Editor, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(4);
}

pub(super) fn click_with(harness: &mut Editor, modifiers: Modifiers, label: &str) {
    harness.get_by_label(label).click_modifiers(modifiers);
    harness.run_steps(6);
}

pub(super) fn type_delay(harness: &mut Editor, text: &str) {
    // 「지연」은 글 라벨에도 있어 입력 칸을 역할로 고른다.
    harness
        .get_by_role_and_label(Role::TextInput, "지연")
        .click();
    harness.run_steps(4);
    press_with(harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text(text.to_owned()));
    harness.run_steps(2);
}

/// 원본 화소 좌표 사이를 끈다.
pub(super) fn drag_crop(harness: &mut Editor, from: (f32, f32), to: (f32, f32)) {
    let at = |(x, y): (f32, f32)| IMAGE_ORIGIN + vec2(x, y) * IMAGE_SCALE;
    let (from, to) = (at(from), at(to));
    harness.hover_at(from);
    harness.drag_at(from);
    harness.hover_at(from + (to - from) / 2.0);
    harness.hover_at(to);
    harness.drop_at(to);
    harness.run_steps(8);
}

pub(super) fn session(harness: &Editor) -> &EditSession {
    &harness.state().session
}

pub(super) fn frames(harness: &Editor) -> usize {
    session(harness).project().frames.len()
}

pub(super) fn selected(harness: &Editor) -> Vec<usize> {
    session(harness).selected().iter().copied().collect()
}

pub(super) fn enabled(harness: &Editor, label: &str) -> bool {
    !harness.get_by_label(label).accesskit_node().is_disabled()
}

pub(super) fn problems(harness: &Editor, size: Vec2) -> Vec<String> {
    layout_problems(harness, egui::Rect::from_min_size(Pos2::ZERO, size))
}

type Setup = fn(&mut Editor);

fn scenes() -> Vec<(&'static str, Sample, Vec2, Setup)> {
    let base = theme::EDITOR_SIZE;
    let min = theme::EDITOR_MIN_SIZE;
    vec![
        ("editor-ready", PLAIN, base, |_| {}),
        ("editor-multi", PLAIN, base, |harness| {
            click(harness, "프레임 2");
            click_with(harness, Modifiers::SHIFT, "프레임 5");
            click_with(harness, Modifiers::COMMAND, "프레임 8");
        }),
        ("editor-playing", PLAIN, base, |harness| {
            press(harness, Key::Space);
            thread::sleep(Duration::from_millis(250));
            harness.run_steps(2);
        }),
        ("editor-delay", PLAIN, base, |harness| {
            click(harness, "프레임 3");
            type_delay(harness, "2500");
        }),
        ("editor-crop", PLAIN, base, |harness| {
            click(harness, "자르기");
            drag_crop(harness, (100.0, 80.0), (420.0, 260.0));
        }),
        ("editor-cropped", PLAIN, base, |harness| {
            click(harness, "자르기");
            drag_crop(harness, (100.0, 80.0), (420.0, 260.0));
            click(harness, "적용");
        }),
        ("editor-one", SINGLE, base, |_| {}),
        ("editor-long", LONG, base, |harness| {
            for _ in 0..500 {
                harness.key_press(Key::ArrowDown);
            }
            harness.run_steps(4);
        }),
        ("editor-undo", PLAIN, base, |harness| {
            press(harness, Key::Delete);
            press(harness, Key::Delete);
            press_with(harness, Modifiers::COMMAND, Key::Z);
        }),
        ("editor-confirm", PLAIN, base, |harness| {
            press(harness, Key::Escape)
        }),
        ("editor-min", LARGE, min, |_| {}),
        ("editor-min-long", LONG, min, |harness| {
            press(harness, Key::End)
        }),
        ("editor-min-crop", PLAIN, min, |harness| {
            click(harness, "자르기")
        }),
        ("editor-wide", PLAIN, vec2(1600.0, 1000.0), |_| {}),
    ]
}

pub fn scenes_to_png(folder: &Path, checks: &Checks) -> Result<()> {
    let work = folder.join("editor-work");
    for scale in [1.0, 1.5] {
        for (name, sample, size, setup) in scenes() {
            let mut harness = open(&work, sample, size, scale)?;
            setup(&mut harness);
            harness.remove_cursor();
            settle(&mut harness);
            let file = file_name(name, scale);
            harness
                .render()
                .map_err(anyhow::Error::msg)?
                .save(folder.join(&file))?;
            let found = problems(&harness, size);
            record(
                checks,
                &format!("16 넘침과 겹침: {file}"),
                found.is_empty(),
                found.join("; "),
            );
            // 대화상자의 회색 덮개 아래는 색이 달라 화소를 재지 않는다.
            if name != "editor-confirm" {
                let long = sample.frames == LONG.frames;
                editor_pixels::check(&mut harness, &file, scale, long, checks);
            }
            if name == "editor-min-crop" {
                let hint = harness
                    .query_by_label("끌어서 자를 영역을 고르세요")
                    .map(|label| label.rect());
                record(
                    checks,
                    &format!("자르기 안내가 한 줄로 들어간다: {file}"),
                    hint.is_some_and(|rect| {
                        rect.height() < 2.0 * theme::META && rect.right() <= size.x
                    }),
                    format!("{hint:?}"),
                );
            }
            close(harness);
        }

        // 로딩 중: 프레임 풀기를 멈춘 채 틀만 선 화면.
        let _ = fs::remove_dir_all(&work);
        let loaded = project(&work, PLAIN)?;
        let session = EditSession::new(egui::Context::default(), work.clone(), loaded, false);
        session.hold_pictures();
        let mut harness = Harness::builder()
            .with_size(theme::EDITOR_SIZE)
            .with_pixels_per_point(scale)
            .with_theme(egui::Theme::Light)
            .with_context_setup(|context| theme::install(context).expect("fonts"))
            .wgpu()
            .build_ui_state(
                |ui, state: &mut State| state.requests.extend(state.session.ui(ui)),
                State {
                    session,
                    requests: Vec::new(),
                },
            );
        harness.run_steps(3);
        harness
            .render()
            .map_err(anyhow::Error::msg)?
            .save(folder.join(file_name("editor-loading", scale)))?;
        close(harness);

        // 실패: 보이는 프레임 파일이 없으면 안내와 다시 시도, 파일이 돌아오면 다시 읽는다.
        let _ = fs::remove_dir_all(&work);
        let broken = project(&work, PLAIN)?;
        let file = work.join("frames").join(&broken.frames[0].file);
        let kept = fs::read(&file)?;
        fs::remove_file(&file)?;
        let mut harness = open_with(work.clone(), broken, theme::EDITOR_SIZE, scale);
        let shown = harness.query_by_label("프레임을 읽지 못했습니다").is_some();
        // 안내가 떠도 재생 줄은 아래 제자리에 있다.
        let row = harness.get_by_label("재생").rect().top();
        let bottom = theme::EDITOR_SIZE.y - theme::SPACE_4 - theme::CONTROL;
        let placed = (row - bottom).abs() <= 1.0;
        harness
            .render()
            .map_err(anyhow::Error::msg)?
            .save(folder.join(file_name("editor-failed", scale)))?;
        fs::write(&file, kept)?;
        click(&mut harness, "다시 시도");
        settle(&mut harness);
        let recovered = harness.query_by_label("프레임을 읽지 못했습니다").is_none();
        record(
            checks,
            &format!("17 프레임 읽기 실패와 다시 시도: {scale}"),
            shown && recovered && placed,
            format!("안내 {shown}, 다시 읽음 {recovered}, 재생 줄 위 {row} (기대 {bottom})"),
        );
        close(harness);
    }
    Ok(())
}
