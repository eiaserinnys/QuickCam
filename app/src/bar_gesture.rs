//! 실제 앱의 조작 막대를 `SendInput`으로 누르고 끌며 녹화할 곳, 틀 창, 막대 창이 움직인 만큼을 잰다.
//! 시각 검수와 실제 조건 측정이 함께 쓴다.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use quickcam_win::{Rect, input, screen};

use crate::recorder_app::QuickCam;
use crate::script::{drag, shot};
use crate::theme;

/// 잡는 곳. 막대에서는 가로가 100% 배율에서 왼쪽 끝부터의 길이, 세로는 가운데다.
/// 틀에서는 크기 손잡이가 없는 변의 4분의 1 자리다.
#[derive(Clone, Copy)]
pub enum Grip {
    /// 왼쪽 안쪽 여백.
    Padding,
    /// 「fps」 글.
    Fps,
    /// 「녹화」 단추 가운데.
    Record,
    /// 가로 크기 칸 가운데.
    WidthField,
    FrameTop,
    FrameLeft,
    FrameRight,
}

impl Grip {
    fn point(self, places: Places, scale: f32) -> Result<(i32, i32)> {
        let Places { region, frame, bar } = places;
        let on_bar = |x: f32| (bar.x + (x * scale).round() as i32, bar.y + bar.height / 2);
        let half = || -> Result<i32> {
            let monitor = screen::monitor_for(region)?;
            Ok((theme::frame_style().thickness as f32 * monitor.scale).round() as i32 / 2)
        };
        let along = (frame.x + frame.width / 4, frame.y + frame.height / 4);
        Ok(match self {
            Self::Padding => on_bar(6.0),
            Self::Fps => on_bar(441.0),
            Self::Record => on_bar(612.0),
            Self::WidthField => on_bar(143.0),
            Self::FrameTop => (along.0, frame.y + half()?),
            Self::FrameLeft => (frame.x + half()?, along.1),
            Self::FrameRight => (frame.right() - half()?, along.1),
        })
    }
}

#[derive(Clone, Copy)]
pub struct Places {
    pub region: Rect,
    pub frame: Rect,
    pub bar: Rect,
}

impl Places {
    pub fn read(app: &QuickCam) -> Result<Self> {
        Ok(Self {
            region: app.region(),
            frame: screen::window_rect(app.frame_hwnd()).context("틀 창이 없습니다")?,
            bar: app
                .hwnd()
                .and_then(screen::window_rect)
                .context("막대 창이 없습니다")?,
        })
    }

    /// 녹화할 곳, 틀, 막대가 `before`에서 움직인 만큼.
    pub fn moved_from(self, before: Self) -> [(i32, i32); 3] {
        let delta = |now: Rect, then: Rect| (now.x - then.x, now.y - then.y);
        [
            delta(self.region, before.region),
            delta(self.frame, before.frame),
            delta(self.bar, before.bar),
        ]
    }
}

pub struct Outcome {
    pub before: Places,
    /// 끌기를 놓기 전. 누르기만 한 조작에는 없다.
    pub held: Option<Places>,
    /// 놓은 뒤 커서를 더 움직이고 난 때.
    pub after: Places,
    pub recording: bool,
}

impl Outcome {
    /// 녹화할 곳과 틀은 정확히, 막대는 1px 안에서 `wanted`만큼 움직였는가.
    pub fn moved_by(&self, wanted: (i32, i32)) -> bool {
        self.held.into_iter().chain([self.after]).all(|now| {
            let [region, frame, bar] = now.moved_from(self.before);
            region == wanted
                && frame == wanted
                && (bar.0 - wanted.0).abs() <= 1
                && (bar.1 - wanted.1).abs() <= 1
        })
    }

    pub fn note(&self) -> String {
        let text = |now: Places| {
            let [region, frame, bar] = now.moved_from(self.before);
            format!("영역 {region:?} 틀 {frame:?} 막대 {bar:?}")
        };
        format!(
            "끄는 중 [{}], 놓은 뒤 [{}], 녹화 중 {}",
            self.held.map(text).unwrap_or_default(),
            text(self.after),
            self.recording
        )
    }
}

pub struct Gesture {
    before: Places,
    held: Option<Places>,
    holding: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    finished: Option<Instant>,
}

impl Gesture {
    fn point(app: &QuickCam, grip: Grip) -> Result<(Places, (i32, i32))> {
        let before = Places::read(app)?;
        let at = grip.point(before, app.context().pixels_per_point())?;
        Ok((before, at))
    }

    fn spawn(
        before: Places,
        holding: Arc<AtomicBool>,
        input: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            before,
            held: None,
            holding,
            thread: thread::spawn(input),
            finished: None,
        }
    }

    /// `by`(화면 화소)만큼 끌고, 놓은 뒤 커서를 더 움직여 끌기가 남지 않았는지 본다.
    /// `picture`가 있으면 놓기 전의 화면을 남긴다.
    pub fn drag(
        app: &QuickCam,
        grip: Grip,
        by: (i32, i32),
        picture: Option<PathBuf>,
    ) -> Result<Self> {
        let (before, from) = Self::point(app, grip)?;
        let monitor = screen::monitor_for(before.region)?.rect;
        let holding = Arc::new(AtomicBool::new(false));
        let held = holding.clone();
        let to = (from.0 + by.0, from.1 + by.1);
        Ok(Self::spawn(before, holding, move || {
            drag(from, to, || {
                held.store(true, Ordering::SeqCst);
                if let Some(path) = picture {
                    let _ = shot(monitor, &path);
                }
                thread::sleep(Duration::from_millis(400));
                held.store(false, Ordering::SeqCst);
            });
            input::move_cursor(to.0 + 30, to.1 + 30);
            thread::sleep(Duration::from_millis(300));
        }))
    }

    /// 누른 채 `wobble`만큼만 움직이고 곧 뗀다.
    pub fn click(app: &QuickCam, grip: Grip, wobble: i32) -> Result<Self> {
        let (before, from) = Self::point(app, grip)?;
        let holding = Arc::new(AtomicBool::new(false));
        Ok(Self::spawn(before, holding, move || {
            let pause = |milliseconds| thread::sleep(Duration::from_millis(milliseconds));
            input::move_cursor(from.0, from.1);
            pause(150);
            input::left_button(true);
            pause(100);
            input::move_cursor(from.0 + wobble, from.1);
            pause(100);
            input::left_button(false);
            pause(300);
        }))
    }

    /// 앱 스레드가 그림마다 부른다. 입력이 끝나고 화면이 가라앉으면 결과를 준다.
    pub fn poll(&mut self, app: &QuickCam) -> Result<Option<Outcome>> {
        if self.holding.load(Ordering::SeqCst) {
            self.held = Some(Places::read(app)?);
        }
        if !self.thread.is_finished() {
            return Ok(None);
        }
        let finished = *self.finished.get_or_insert_with(Instant::now);
        if finished.elapsed() < Duration::from_millis(600) {
            return Ok(None);
        }
        Ok(Some(Outcome {
            before: self.before,
            held: self.held,
            after: Places::read(app)?,
            recording: app.recording_dir().is_some(),
        }))
    }
}
