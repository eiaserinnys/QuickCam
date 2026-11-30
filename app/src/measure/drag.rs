//! 대기 중 조작 막대와 녹화 틀 끌기를 실제 앱에서 `SendInput`으로 재현한다. 모니터와 배율을 바꿔 가며
//! 녹화할 곳, 틀 창, 막대 창이 움직인 만큼을 남긴다. 판정은 `scripts/measure/analyze.py`가 한다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use quickcam_win::testbed::MARKER_MARGIN;
use quickcam_win::{Rect, Target, screen};
use serde_json::{Value, json};

use super::{Report, Testbed, rect_json};
use crate::bar_gesture::{Gesture, Grip, Outcome, Places};
use crate::recorder_app::QuickCam;
use crate::script::{Drive, shot};
use crate::theme;

const TITLE: &str = "QuickCam measure drag";

#[derive(Clone, Copy)]
enum Setup {
    /// 앞 조작이 남긴 그대로.
    Keep,
    /// 화면 가운데 위쪽의 영역. 막대는 위에 놓인다.
    Middle,
    /// 화면 위쪽 끝의 영역. 막대는 아래에 놓인다.
    Top,
    Window,
}

struct Case {
    name: &'static str,
    setup: Setup,
    grip: Grip,
    /// 끌 만큼(화면 화소). 누르기만 하는 조작은 그동안 흔들리는 만큼.
    by: (i32, i32),
    click: bool,
}

const fn case(name: &'static str, setup: Setup, grip: Grip, by: (i32, i32)) -> Case {
    Case {
        name,
        setup,
        grip,
        by,
        click: false,
    }
}

/// 막대는 끌어 옮긴 쪽을 지키므로 아래에 두는 조작 뒤에는 창 녹화가 온다. 녹화는 마지막이다.
const CASES: [Case; 13] = [
    case("padding", Setup::Middle, Grip::Padding, (120, 80)),
    case("fps", Setup::Keep, Grip::Fps, (-80, 40)),
    case("record-drag", Setup::Keep, Grip::Record, (60, 40)),
    case("width-field", Setup::Middle, Grip::WidthField, (40, 0)),
    case("to-top", Setup::Middle, Grip::Padding, (0, -1000)),
    // 영역은 화면 아래 끝에서 멈추고 커서만 막대 밖으로 더 내려간 채 놓는다.
    case("to-bottom", Setup::Middle, Grip::Padding, (0, 700)),
    case("below", Setup::Top, Grip::Padding, (0, 200)),
    case("window", Setup::Window, Grip::Padding, (100, 60)),
    case("frame-move", Setup::Middle, Grip::FrameTop, (80, 60)),
    // 커서는 화면 끝에서 멈추지만 잡은 변 바깥의 영역은 어느 화면에도 걸치지 않게 된다.
    case("frame-down", Setup::Middle, Grip::FrameTop, (0, 1000)),
    case("frame-side", Setup::Middle, Grip::FrameLeft, (2500, 0)),
    Case {
        name: "record-click",
        setup: Setup::Middle,
        grip: Grip::Record,
        by: (3, 0),
        click: true,
    },
    case("recording-drag", Setup::Keep, Grip::Padding, (100, 0)),
];

struct DragScript {
    folder: PathBuf,
    name: String,
    monitor: screen::Monitor,
    window: isize,
    results: Arc<Mutex<Report>>,
    cases: Vec<Value>,
    index: usize,
    by: (i32, i32),
    gesture: Option<Gesture>,
    since: Instant,
    ready: bool,
    done: bool,
}

fn places_json(places: Places) -> Value {
    json!({
        "region": rect_json(places.region),
        "frame": rect_json(places.frame),
        "bar": rect_json(places.bar),
    })
}

impl DragScript {
    fn picture(&self, case: &str, moment: &str) -> PathBuf {
        self.folder
            .join(format!("{}-{case}-{moment}.png", self.name))
    }

    fn prepare(&mut self, app: &mut QuickCam, setup: Setup) {
        let origin = self.monitor.rect;
        let region = |top| {
            Target::Region(Rect {
                x: origin.x + 300,
                y: origin.y + top,
                width: 640,
                height: 400,
            })
        };
        match setup {
            Setup::Keep => return,
            Setup::Middle => app.use_target(region(400)),
            // 틀 두께보다 아래라야 틀의 네 변이 모두 바깥에 있다.
            Setup::Top => app.use_target(region(30)),
            Setup::Window => app.use_target(Target::Window(self.window)),
        }
        self.since = Instant::now();
    }

    /// 가로 칸 안에서 글이 골라진 바탕색 화소의 수.
    fn selected_pixels(&self, app: &QuickCam) -> Result<usize> {
        let bar = Places::read(app)?.bar;
        let scale = app.context().pixels_per_point();
        let px = |points: f32| (points * scale).round() as i32;
        let area = Rect {
            // 테두리와 여백 13, 영역/창 90, 간격 12 다음이 56 폭의 가로 칸이다.
            x: bar.x + px(115.0),
            y: bar.y + bar.height / 2 - px(8.0),
            width: px(56.0),
            height: px(16.0),
        };
        let bitmap = screen::capture_screen(area)?;
        let [r, g, b, _] = theme::SURFACE_HOVER.to_array();
        Ok((0..area.height)
            .flat_map(|y| (0..area.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                bitmap
                    .pixel(x, y)
                    .iter()
                    .zip([r, g, b])
                    .all(|(&found, wanted)| found.abs_diff(wanted) <= 2)
            })
            .count())
    }

    /// 옆으로 넘기는 끌기는 다른 모니터가 없는 쪽으로 간다.
    fn grip_and_by(&self, case: &Case) -> (Grip, (i32, i32)) {
        let right = self.monitor.rect.right();
        let neighbor_on_right = screen::monitors().iter().any(|other| other.rect.x >= right);
        if case.name == "frame-side" && neighbor_on_right {
            return (Grip::FrameRight, (-case.by.0, 0));
        }
        (case.grip, case.by)
    }

    fn start(&mut self, app: &mut QuickCam) -> Result<()> {
        let case = &CASES[self.index];
        let (grip, by) = self.grip_and_by(case);
        self.by = by;
        if case.name == "padding" {
            shot(self.monitor.rect, &self.picture(case.name, "before"))?;
        }
        self.gesture = Some(if case.click {
            Gesture::click(app, grip, by.0)?
        } else {
            let held = self.picture(case.name, "held");
            Gesture::drag(app, grip, by, Some(held))?
        });
        Ok(())
    }

    fn keep(&mut self, app: &QuickCam, outcome: Outcome) -> Result<()> {
        let case = &CASES[self.index];
        let mut value = json!({
            "name": case.name,
            "by": [self.by.0, self.by.1],
            "before": places_json(outcome.before),
            "held": outcome.held.map(places_json),
            "after": places_json(outcome.after),
            "recording": outcome.recording,
        });
        if case.name == "width-field" {
            value["selected_px"] = json!(self.selected_pixels(app)?);
        }
        shot(self.monitor.rect, &self.picture(case.name, "after"))?;
        self.cases.push(value);
        self.results
            .lock()
            .expect("results")
            .insert("cases".into(), json!(self.cases));
        Ok(())
    }

    fn drive(&mut self, app: &mut QuickCam) -> Result<()> {
        if let Some(message) = app.error() {
            anyhow::bail!("{message}");
        }
        // 다른 배율의 모니터로 옮긴 창이 제 크기를 찾을 때까지 기다린다.
        if self.since.elapsed() < Duration::from_millis(2000) {
            return Ok(());
        }
        if self.index == CASES.len() {
            self.finish(app);
            return Ok(());
        }
        if let Some(gesture) = &mut self.gesture {
            if let Some(outcome) = gesture.poll(app)? {
                self.gesture = None;
                self.keep(app, outcome)?;
                self.index += 1;
                self.ready = false;
            }
            return Ok(());
        }
        if !self.ready {
            self.ready = true;
            self.prepare(app, CASES[self.index].setup);
            return Ok(());
        }
        self.start(app)
    }

    fn finish(&mut self, app: &mut QuickCam) {
        self.done = true;
        app.discard_and_close();
    }
}

impl Drive for DragScript {
    fn advance(&mut self, app: &mut QuickCam) {
        if self.done {
            return;
        }
        app.context()
            .request_repaint_after(Duration::from_millis(50));
        if let Err(error) = self.drive(app) {
            self.results
                .lock()
                .expect("results")
                .insert("error".into(), json!(format!("{error:#}")));
            self.finish(app);
        }
    }

    fn finished(&self) -> bool {
        self.done
    }
}

pub fn run(folder: &Path, name: &str, monitor: &str, report: &mut Report) -> Result<()> {
    let primary = monitor == "primary";
    let monitor = screen::monitors()
        .into_iter()
        .find(|candidate| candidate.primary == primary)
        .context("그 모니터가 없습니다")?;
    report.insert("monitor".into(), rect_json(monitor.rect));
    report.insert("work".into(), rect_json(monitor.work));
    report.insert("scale".into(), json!(monitor.scale));

    let area = Rect {
        x: monitor.rect.x + 1000,
        y: monitor.rect.y + 500,
        width: 480 + 2 * MARKER_MARGIN,
        height: 300 + 2 * MARKER_MARGIN,
    };
    let _marker = Testbed::spawn("markers", area, &[TITLE])?;
    std::thread::sleep(Duration::from_secs(2));
    let window = screen::pickable_windows()
        .into_iter()
        .find(|window| window.title == TITLE)
        .context("시험 창을 찾지 못했습니다")?;

    let results = Arc::new(Mutex::new(Report::new()));
    let script = DragScript {
        folder: folder.to_owned(),
        name: name.to_owned(),
        monitor,
        window: window.hwnd,
        results: results.clone(),
        cases: Vec::new(),
        index: 0,
        by: (0, 0),
        gesture: None,
        since: Instant::now(),
        ready: false,
        done: false,
    };
    let launched = crate::launch(Some(Box::new(script)));
    report.extend(std::mem::take(&mut *results.lock().expect("results")));
    launched
}
