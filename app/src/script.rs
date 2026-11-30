//! `--visual-check`가 실제 앱을 녹화, 정지, 편집, 저장, 다시 편집까지 몰고 가며 화면을 찍는다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use quickcam_core::estimate::mp4_dimensions;
use quickcam_core::inspect;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::Project;
use quickcam_win::{Rect, input, screen};

use crate::bar::BarAction;
use crate::recorder_app::QuickCam;
use crate::save_view::Stage;
use crate::theme;
use crate::visual_check::bar_drags::BarDrags;

#[derive(Clone)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub note: String,
}

pub type Checks = Arc<Mutex<Vec<Check>>>;

pub fn record(checks: &Checks, name: &str, passed: bool, note: impl Into<String>) {
    checks.lock().expect("checks").push(Check {
        name: name.into(),
        passed,
        note: note.into(),
    });
}

/// 화면의 한 부분을 PNG로 남긴다.
pub fn shot(area: Rect, path: &Path) -> Result<screen::Bitmap> {
    let screen_area = screen::virtual_screen();
    let left = area.x.max(screen_area.x);
    let top = area.y.max(screen_area.y);
    let area = Rect {
        x: left,
        y: top,
        width: area.right().min(screen_area.right()) - left,
        height: area.bottom().min(screen_area.bottom()) - top,
    };
    let bitmap = screen::capture_screen(area)?;
    image::save_buffer(
        path,
        &bitmap.rgba(),
        bitmap.width as u32,
        bitmap.height as u32,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bitmap)
}

fn around(rects: &[Rect]) -> Rect {
    const MARGIN: i32 = 24;
    let left = rects.iter().map(|r| r.x).min().unwrap_or(0) - MARGIN;
    let top = rects.iter().map(|r| r.y).min().unwrap_or(0) - MARGIN;
    let right = rects.iter().map(|r| r.right()).max().unwrap_or(0) + MARGIN;
    let bottom = rects.iter().map(|r| r.bottom()).max().unwrap_or(0) + MARGIN;
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

pub struct Script {
    folder: PathBuf,
    checks: Checks,
    step: usize,
    since: Instant,
    /// 편집기가 처음 뜬 때의 프레임 수.
    frames: usize,
    /// 저장할 영상의 계획 길이(ms), FPS, mp4 크기.
    planned: (u64, u32, (u32, u32)),
    /// 저장 창 요약에 있어야 할 크기와 길이.
    summary: String,
    /// 창 모서리를 끄는 스레드. 크기 바꾸기는 앱 스레드가 입력을 받아야 하므로 따로 끈다.
    dragging: Option<std::thread::JoinHandle<()>>,
    bar_drags: BarDrags,
}

const DONE: usize = 100;

/// 시각 검수나 측정처럼 실제 앱을 몰고 가는 대본.
pub trait Drive {
    fn advance(&mut self, app: &mut QuickCam);
    fn finished(&self) -> bool;
}

impl Drive for Script {
    fn advance(&mut self, app: &mut QuickCam) {
        Script::advance(self, app);
    }

    fn finished(&self) -> bool {
        Script::finished(self)
    }
}

/// 제목 줄을 눌러 창을 맨 앞에 둔다. 화면 안쪽은 건드리지 않는다.
fn activate(app: &QuickCam) {
    if let Some(window) = app.hwnd().and_then(screen::window_rect) {
        input::move_cursor(window.x + window.width / 2, window.y + 12);
        input::left_button(true);
        input::left_button(false);
    }
}

/// 왼쪽 단추를 누른 채 `from`에서 `to`까지 옮긴다. `held`는 놓기 전에 부른다.
pub fn drag(from: (i32, i32), to: (i32, i32), held: impl FnOnce()) {
    let pause = |milliseconds| std::thread::sleep(Duration::from_millis(milliseconds));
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

/// 편집기 도구줄의 크기와 길이(0.1초).
fn summary_of(project: &Project) -> String {
    let (width, height) = project.output_size();
    let tenths = SavePlan::new(project).total_us / 100_000;
    format!(
        "{width}×{height} · {:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

/// 창 안쪽이 편집기의 가장 작은 크기 이상인지.
fn editor_fits(app: &QuickCam) -> (bool, Option<egui::Vec2>) {
    let inner = app
        .context()
        .input(|input| input.viewport().inner_rect.map(|rect| rect.size()));
    let fits = inner.is_some_and(|size| {
        size.x >= theme::EDITOR_MIN_SIZE.x - 1.0 && size.y >= theme::EDITOR_MIN_SIZE.y - 1.0
    });
    (fits, inner)
}

impl Script {
    pub fn new(folder: PathBuf, checks: Checks) -> Self {
        Self {
            folder,
            checks,
            step: 0,
            since: Instant::now(),
            frames: 0,
            planned: (0, 1, (0, 0)),
            summary: String::new(),
            dragging: None,
            bar_drags: BarDrags::default(),
        }
    }

    pub fn finished(&self) -> bool {
        self.step == DONE
    }

    fn waited(&self, milliseconds: u64) -> bool {
        self.since.elapsed() >= Duration::from_millis(milliseconds)
    }

    fn next(&mut self) {
        self.step += 1;
        self.since = Instant::now();
    }

    fn picture(&self, app: &QuickCam, name: &str, with_frame: bool) {
        let mut rects: Vec<Rect> = app
            .hwnd()
            .and_then(screen::window_rect)
            .into_iter()
            .collect();
        if with_frame {
            rects.extend(screen::window_rect(app.frame_hwnd()));
        }
        let result = shot(around(&rects), &self.folder.join(name));
        record(
            &self.checks,
            name,
            result.is_ok() && !rects.is_empty(),
            result.err().map_or_else(String::new, |e| format!("{e:#}")),
        );
    }

    /// 녹화에 담길 변화를 만든다.
    fn stir(&self, app: &QuickCam) {
        if let Some(frame) = screen::window_rect(app.frame_hwnd()) {
            let step = (self.since.elapsed().as_millis() / 20 % 100) as i32;
            input::move_cursor(frame.x + 40 + step, frame.y + 40 + step);
        }
    }

    pub fn advance(&mut self, app: &mut QuickCam) {
        if self.finished() {
            return;
        }
        let context = app.context();
        context.request_repaint_after(Duration::from_millis(50));
        if let Some(message) = app.error() {
            record(&self.checks, "앱 흐름", false, message);
            self.finish(app);
            return;
        }
        match self.step {
            0 if self.waited(2500) => {
                match self.bar_drags.ready(app, &self.checks) {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        record(&self.checks, "앱 흐름", false, format!("{error:#}"));
                        self.finish(app);
                        return;
                    }
                }
                self.picture(app, "app-ready.png", true);
                let corner = app.hwnd().and_then(screen::window_rect);
                let clipped = corner.is_some_and(|rect| {
                    screen::window_at(rect.x + 2, rect.y + 2) != app.hwnd()
                        && screen::window_at(rect.x + rect.width / 2, rect.y + 2) == app.hwnd()
                });
                record(
                    &self.checks,
                    "막대 창의 모서리가 둥글게 잘린다",
                    clipped,
                    "",
                );
                app.bar_action(BarAction::Record);
                self.next();
            }
            1 | 3 => {
                if !self.bar_drags.busy() {
                    self.stir(app);
                }
                if self.step == 1 && self.waited(1500) {
                    match self.bar_drags.recording(app, &self.checks) {
                        Ok(true) => {}
                        Ok(false) => return,
                        Err(error) => {
                            record(&self.checks, "앱 흐름", false, format!("{error:#}"));
                            self.finish(app);
                            return;
                        }
                    }
                    self.picture(app, "app-recording.png", true);
                    app.bar_action(BarAction::Pause);
                    self.next();
                } else if self.step == 3 && self.waited(1000) {
                    app.bar_action(BarAction::Stop);
                    self.next();
                }
            }
            2 if self.waited(800) => {
                self.picture(app, "app-paused.png", true);
                app.bar_action(BarAction::Resume);
                self.next();
            }
            4 if self.waited(2500) => {
                self.picture(app, "app-edit.png", false);
                let count = app
                    .editor()
                    .map_or(0, |editor| editor.project().frames.len());
                self.frames = count;
                let fits = editor_fits(app);
                record(
                    &self.checks,
                    "실제 앱: 정지하면 편집기가 뜨고 최소 크기 이상",
                    count > 1 && fits.0,
                    format!("프레임 {count}장, 창 {:?}", fits.1),
                );
                activate(app);
                self.next();
            }
            5 if self.waited(500) => {
                input::press_key(input::DELETE);
                self.next();
            }
            6 if self.waited(1000) => {
                self.picture(app, "app-edit-deleted.png", false);
                let (count, planned) = app.editor().map_or((0, (0, 1, (0, 0))), |editor| {
                    let project = editor.project();
                    let (width, height) = project.output_size();
                    let planned = (
                        SavePlan::new(project).total_us / 1000,
                        project.fps,
                        mp4_dimensions(width, height),
                    );
                    (project.frames.len(), planned)
                });
                self.planned = planned;
                self.summary = app
                    .editor()
                    .map_or_else(String::new, |editor| summary_of(editor.project()));
                record(
                    &self.checks,
                    "실제 앱: Delete 키로 1장 지우기",
                    count + 1 == self.frames,
                    format!("{}장 → {count}장", self.frames),
                );
                // 처음 초점은 「저장」이다.
                input::press_key(input::ENTER);
                self.next();
            }
            7 if self.waited(1500) => {
                self.picture(app, "app-edit-save.png", false);
                let summary = app
                    .session()
                    .map_or_else(String::new, |session| session.model.summary.clone());
                record(
                    &self.checks,
                    "실제 앱: 저장 창 요약은 편집기와 같은 순서와 시간 꼴",
                    summary == self.summary,
                    format!("`{summary}` (기대 `{}`)", self.summary),
                );
                let path = self.folder.join("app-saved.mp4");
                match app.session() {
                    Some(session) => session.save(path),
                    None => record(&self.checks, "앱 흐름", false, "저장 창이 없습니다"),
                }
                self.next();
            }
            8 => {
                let stage = app.session().map(|session| session.model.stage.clone());
                let outcome = match stage {
                    Some(Stage::Saved(name)) => Some((true, name)),
                    Some(Stage::Failed(reason)) => Some((false, reason)),
                    None => Some((false, "저장 창이 없습니다".into())),
                    _ if self.waited(60_000) => Some((false, "60초 안에 끝나지 않았습니다".into())),
                    _ => None,
                };
                if let Some((passed, note)) = outcome {
                    record(
                        &self.checks,
                        "실제 앱의 녹화, 일시정지, 정지, 편집, mp4 저장",
                        passed,
                        note,
                    );
                    let saved = self.matches_plan();
                    record(
                        &self.checks,
                        "실제 앱: 저장한 mp4가 편집 결과와 같다",
                        saved.is_ok(),
                        saved.map_or_else(|error| format!("{error:#}"), |note| note),
                    );
                    self.next();
                }
            }
            9 if self.waited(800) => {
                self.picture(app, "app-saved.png", false);
                app.edit_again();
                self.next();
            }
            10 if self.waited(1500) => {
                self.picture(app, "app-edit-back.png", false);
                self.kept(
                    app,
                    "실제 앱: 「편집」으로 돌아와도 편집과 되돌리기 이력이 남는다",
                );
                // 창보다 훨씬 안쪽까지 끌어 가장 작은 크기에 걸리게 한다.
                self.drag_corner(app, |window, _| (window.x + 100, window.y + 100));
                self.next();
            }
            11 if self.dragged() => {
                self.picture(app, "app-edit-small.png", false);
                let (fits, size) = editor_fits(app);
                let clamped = size
                    .is_some_and(|size| (size - theme::EDITOR_MIN_SIZE).abs().max_elem() <= 2.0);
                record(
                    &self.checks,
                    "18 실제 앱: 모서리를 끌어도 편집기 창은 최소 크기에서 멈춘다",
                    fits && clamped,
                    format!("{size:?}"),
                );
                self.drag_corner(app, |_, screen_area| {
                    (screen_area.right() - 8, screen_area.bottom() - 64)
                });
                self.next();
            }
            12 if self.dragged() => {
                self.picture(app, "app-edit-large.png", false);
                self.kept(app, "18 실제 앱: 창 크기를 바꿔도 편집이 남는다");
                let size = editor_fits(app).1;
                let grown = size.is_some_and(|size| {
                    size.x > theme::EDITOR_MIN_SIZE.x + 50.0
                        && size.y > theme::EDITOR_MIN_SIZE.y + 20.0
                });
                record(
                    &self.checks,
                    "18 실제 앱: 모서리를 끌어 창을 키운다",
                    grown,
                    format!("{size:?}"),
                );
                activate(app);
                self.next();
            }
            13 if self.waited(500) => {
                input::press_key(input::DELETE);
                self.next();
            }
            14 if self.waited(500) => {
                input::press_key(input::ESCAPE);
                self.next();
            }
            15 if self.waited(800) => {
                self.picture(app, "app-edit-confirm.png", false);
                let asked = app.editor().is_some_and(|editor| editor.is_confirming());
                record(
                    &self.checks,
                    "실제 앱: 저장 뒤 고치고 Esc를 누르면 버릴지 묻는다",
                    asked,
                    "",
                );
                self.finish(app);
            }
            _ => {}
        }
    }

    /// 오른쪽 아래 모서리(그림자 자리의 크기 조절 테두리)를 잡아 `to`까지 끈다.
    fn drag_corner(&mut self, app: &QuickCam, to: fn(Rect, Rect) -> (i32, i32)) {
        let Some(window) = app.hwnd().and_then(screen::window_rect) else {
            return;
        };
        let from = (window.right() + 2, window.bottom() + 2);
        let to = to(window, screen::virtual_screen());
        self.dragging = Some(std::thread::spawn(move || drag(from, to, || {})));
    }

    fn dragged(&self) -> bool {
        self.dragging
            .as_ref()
            .is_none_or(|thread| thread.is_finished())
            && self.waited(2500)
    }

    fn kept(&self, app: &QuickCam, name: &str) {
        let state = app
            .editor()
            .map(|editor| (editor.project().frames.len(), editor.can_undo()));
        record(
            &self.checks,
            name,
            state == Some((self.frames.saturating_sub(1), true)),
            format!("{state:?}"),
        );
    }

    fn matches_plan(&self) -> Result<String> {
        let (planned_ms, fps, size) = self.planned;
        let info = inspect::mp4(&self.folder.join("app-saved.mp4"))?;
        let slack = 2000 / u64::from(fps.max(1)) + 1;
        let note = format!(
            "계획 {planned_ms}ms {size:?}, 파일 {}ms {:?}",
            info.duration_ms, info.size
        );
        ensure!(
            info.duration_ms.abs_diff(planned_ms) <= slack && info.size == Some(size),
            "{note}"
        );
        Ok(note)
    }

    fn finish(&mut self, app: &mut QuickCam) {
        self.step = DONE;
        app.discard_and_close();
    }
}
