//! `--visual-check`가 실제 앱을 녹화, 일시정지, 정지, 저장까지 몰고 가며 화면을 찍는다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use quickcam_win::{Rect, input, screen};

use crate::bar::BarAction;
use crate::recorder_app::QuickCam;
use crate::save_view::Stage;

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

impl Script {
    pub fn new(folder: PathBuf, checks: Checks) -> Self {
        Self {
            folder,
            checks,
            step: 0,
            since: Instant::now(),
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
                self.stir(app);
                if self.step == 1 && self.waited(1500) {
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
            4 if self.waited(2000) => {
                self.picture(app, "app-save.png", false);
                let path = self.folder.join("app-saved.mp4");
                match app.session() {
                    Some(session) => session.save(path),
                    None => record(&self.checks, "앱 흐름", false, "저장 창이 없습니다"),
                }
                self.next();
            }
            5 => {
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
                        "실제 앱의 녹화, 일시정지, 정지, mp4 저장",
                        passed,
                        note,
                    );
                    self.next();
                }
            }
            6 if self.waited(800) => {
                self.picture(app, "app-saved.png", false);
                self.finish(app);
            }
            _ => {}
        }
    }

    fn finish(&mut self, app: &mut QuickCam) {
        self.step = DONE;
        app.discard_and_close();
    }
}
