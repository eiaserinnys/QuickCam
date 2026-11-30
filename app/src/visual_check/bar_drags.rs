//! 실제 앱에서 조작 막대를 끈다. 대기 중 빈 곳, 「fps」, 「녹화」에서 시작한 끌기는 틀과 막대를 함께
//! 옮기고, 녹화 중의 끌기는 아무것도 옮기지 않는다.

use std::time::{Duration, Instant};

use anyhow::Result;
use quickcam_win::{Rect, Target, screen};

use crate::bar_gesture::{Gesture, Grip, Outcome};
use crate::recorder_app::QuickCam;
use crate::script::{Checks, record};

const READY: [(&str, Grip, (i32, i32)); 3] = [
    ("빈 곳", Grip::Padding, (120, 80)),
    ("「fps」 글", Grip::Fps, (-80, 40)),
    ("「녹화」 단추", Grip::Record, (60, 40)),
];

#[derive(Default)]
pub struct BarDrags {
    stage: usize,
    gesture: Option<Gesture>,
    original: Option<Rect>,
    since: Option<Instant>,
}

impl BarDrags {
    /// 조작을 넣는 동안에는 대본이 커서를 움직이지 않는다.
    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }

    fn settled(&self) -> bool {
        self.since
            .is_some_and(|since| since.elapsed() >= Duration::from_millis(800))
    }

    fn finished(&mut self, app: &QuickCam) -> Result<Option<Outcome>> {
        let outcome = match &mut self.gesture {
            Some(gesture) => gesture.poll(app)?,
            None => None,
        };
        if outcome.is_some() {
            self.gesture = None;
        }
        Ok(outcome)
    }

    /// 대기 중의 끌기. 마치고 녹화할 곳을 되돌린 뒤 `true`.
    pub fn ready(&mut self, app: &mut QuickCam, checks: &Checks) -> Result<bool> {
        let last = READY.len();
        match self.stage {
            0 => {
                // 끄는 만큼 옮겨도 화면 안에 남는 자리.
                let monitor = screen::primary_monitor()?.rect;
                self.original = Some(app.region());
                app.use_target(Target::Region(Rect {
                    x: monitor.x + 200,
                    y: monitor.y + 250,
                    width: 480,
                    height: 300,
                }));
                self.since = Some(Instant::now());
                self.stage = 1;
            }
            1 if self.settled() => {
                let (_, grip, by) = READY[0];
                self.gesture = Some(Gesture::drag(app, grip, by, None)?);
                self.stage = 2;
            }
            stage if (2..2 + last).contains(&stage) => {
                if let Some(outcome) = self.finished(app)? {
                    let (name, _, by) = READY[stage - 2];
                    record(
                        checks,
                        &format!("설계 8 막대 끌기: {name}에서 {by:?}"),
                        outcome.moved_by(by) && !outcome.recording,
                        outcome.note(),
                    );
                    if let Some(&(_, grip, by)) = READY.get(stage - 1) {
                        self.gesture = Some(Gesture::drag(app, grip, by, None)?);
                    } else if let Some(original) = self.original {
                        app.use_target(Target::Region(original));
                        self.since = Some(Instant::now());
                    }
                    self.stage += 1;
                }
            }
            stage if stage == 2 + last => return Ok(self.settled()),
            _ => {}
        }
        Ok(false)
    }

    /// 녹화 중의 끌기. 마치면 `true`.
    pub fn recording(&mut self, app: &QuickCam, checks: &Checks) -> Result<bool> {
        if self.gesture.is_none() {
            self.gesture = Some(Gesture::drag(app, Grip::Padding, (100, 0), None)?);
            return Ok(false);
        }
        let Some(outcome) = self.finished(app)? else {
            return Ok(false);
        };
        record(
            checks,
            "설계 8 막대 끌기: 녹화 중에는 움직이지 않는다",
            outcome.moved_by((0, 0)) && outcome.recording,
            outcome.note(),
        );
        Ok(true)
    }
}
