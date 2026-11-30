//! 알려진 물리 좌표에 표식을 그린 창을 띄우고, 실제 앱의 고르기 덮개를 `SendInput`으로 써서
//! 고른 뒤 녹화한다. 고른 좌표, 녹화 틀, 막대, 첫 프레임의 표식 자리를 잰다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use quickcam_core::project::Project;
use quickcam_win::testbed::{
    MARKER_BOTTOM_RIGHT, MARKER_MARGIN, MARKER_SIDE, MARKER_TOP_LEFT, outer_rect,
};
use quickcam_win::{Rect, input, screen};
use serde_json::{Value, json};

use super::{Report, Testbed, rect_json};
use crate::bar::BarAction;
use crate::recorder_app::QuickCam;
use crate::script::{Drive, shot};
use crate::theme;

const TITLE: &str = "QuickCam measure marker";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Region,
    Window,
}

struct Plan {
    folder: PathBuf,
    name: String,
    kind: Kind,
    monitor: screen::Monitor,
    marker: isize,
    /// 고른 뒤 녹화할 곳이 돼야 하는 사각형.
    expected: Rect,
}

fn inflate(rect: Rect, by: i32) -> Rect {
    Rect {
        x: rect.x - by,
        y: rect.y - by,
        width: rect.width + 2 * by,
        height: rect.height + 2 * by,
    }
}

fn error_px(measured: Rect, expected: Rect) -> i32 {
    [
        measured.x - expected.x,
        measured.y - expected.y,
        measured.width - expected.width,
        measured.height - expected.height,
    ]
    .into_iter()
    .map(i32::abs)
    .max()
    .unwrap_or(0)
}

fn compare(measured: Option<Rect>, expected: Rect) -> Value {
    json!({
        "expected": rect_json(expected),
        "measured": measured.map(rect_json),
        "error_px": measured.map(|measured| error_px(measured, expected)),
    })
}

/// 녹화 틀은 녹화할 곳 바깥, 막대는 틀 위에 있어야 한다.
fn placement(app: &QuickCam, plan: &Plan) -> Value {
    let region = app.region();
    let scale = plan.monitor.scale;
    let style = theme::frame_style();
    let thickness = (style.thickness as f32 * scale).round() as i32;
    let frame = compare(
        screen::window_rect(app.frame_hwnd()),
        inflate(region, thickness),
    );
    let bar = app.hwnd().and_then(screen::window_rect);
    let edge = (style.thickness as f32 * scale) as i32;
    let gap = edge + (theme::BAR_GAP * scale) as i32;
    let height = (theme::BAR_HEIGHT * scale).round() as i32;
    json!({
        "frame": frame,
        "bar": {
            "visible_rect": bar.map(rect_json),
            "window_rect": app.hwnd().and_then(outer_rect).map(rect_json),
            "expected_x": region.x - edge,
            "expected_bottom": region.y - gap,
            "expected_height": height,
            "pixels_per_point": app.context().pixels_per_point(),
            "error_px": bar.map(|bar| {
                (bar.x - (region.x - edge)).abs()
                    .max((bar.bottom() - (region.y - gap)).abs())
                    .max((bar.height - height).abs())
            }),
        },
    })
}

/// 프레임에서 그 색이 차지한 사각형.
fn find(rgb: &[u8], width: usize, color: [u8; 3]) -> Option<Rect> {
    let mut bounds: Option<(i32, i32, i32, i32)> = None;
    for (index, pixel) in rgb.chunks_exact(3).enumerate() {
        if pixel.iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 40) {
            let (x, y) = ((index % width) as i32, (index / width) as i32);
            let (left, top, right, bottom) = bounds.unwrap_or((x, y, x, y));
            bounds = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
        }
    }
    bounds.map(|(left, top, right, bottom)| Rect {
        x: left,
        y: top,
        width: right - left + 1,
        height: bottom - top + 1,
    })
}

fn first_frame(plan: &Plan, dir: &Path) -> Result<Value> {
    let project = Project::load(dir)?;
    let rgb = project.read_frame(dir, 0)?;
    image::save_buffer(
        plan.folder.join(format!("{}-frame.png", plan.name)),
        &rgb,
        project.width,
        project.height,
        image::ExtendedColorType::Rgb8,
    )?;
    // 영역을 골랐으면 표식이 프레임의 모서리에, 창을 골랐으면 여백만큼 안쪽에 있다.
    let inset = match plan.kind {
        Kind::Region => 0,
        Kind::Window => MARKER_MARGIN,
    };
    let (width, height) = (plan.expected.width, plan.expected.height);
    let top_left = Rect {
        x: inset,
        y: inset,
        width: MARKER_SIDE,
        height: MARKER_SIDE,
    };
    let bottom_right = Rect {
        x: width - inset - MARKER_SIDE,
        y: height - inset - MARKER_SIDE,
        ..top_left
    };
    let size = project.width as usize;
    Ok(json!({
        "size": [project.width, project.height],
        "expected_size": [width, height],
        "size_error_px": (project.width as i32 - width).abs()
            .max((project.height as i32 - height).abs()),
        "top_left_marker": compare(find(&rgb, size, MARKER_TOP_LEFT), top_left),
        "bottom_right_marker": compare(find(&rgb, size, MARKER_BOTTOM_RIGHT), bottom_right),
    }))
}

/// 덮개에 실제 마우스 입력을 넣는다. 영역은 끌고, 창은 누른다.
fn pick_with_mouse(kind: Kind, target: Rect, picture: PathBuf, monitor: Rect) {
    let pause = |milliseconds| thread::sleep(Duration::from_millis(milliseconds));
    let center = (target.x + target.width / 2, target.y + target.height / 2);
    match kind {
        Kind::Region => {
            input::move_cursor(target.x, target.y);
            pause(200);
            input::left_button(true);
            pause(200);
            for step in 1..=8 {
                input::move_cursor(
                    target.x + target.width * step / 8,
                    target.y + target.height * step / 8,
                );
                pause(30);
            }
            pause(400);
            let _ = shot(monitor, &picture);
            input::left_button(false);
        }
        Kind::Window => {
            input::move_cursor(center.0 - 10, center.1);
            pause(200);
            input::move_cursor(center.0, center.1);
            pause(500);
            let _ = shot(monitor, &picture);
            input::left_button(true);
            input::left_button(false);
        }
    }
}

struct DisplayScript {
    plan: Plan,
    results: Arc<Mutex<Report>>,
    step: usize,
    since: Instant,
    mouse: Option<JoinHandle<()>>,
    recording: Option<PathBuf>,
}

const DONE: usize = 100;

impl DisplayScript {
    fn waited(&self, milliseconds: u64) -> bool {
        self.since.elapsed() >= Duration::from_millis(milliseconds)
    }

    fn next(&mut self) {
        self.step += 1;
        self.since = Instant::now();
    }

    fn insert(&self, key: &str, value: Value) {
        self.results
            .lock()
            .expect("results")
            .insert(key.into(), value);
    }

    fn picture(&self, suffix: &str) -> PathBuf {
        self.plan
            .folder
            .join(format!("{}-{suffix}.png", self.plan.name))
    }

    fn drive(&mut self, app: &mut QuickCam) -> Result<()> {
        if let Some(message) = app.error() {
            bail!("{message}");
        }
        match self.step {
            0 if self.waited(2500) => {
                app.bar_action(match self.plan.kind {
                    Kind::Region => BarAction::PickRegion,
                    Kind::Window => BarAction::PickWindow,
                });
                self.next();
            }
            1 if self.waited(1500) => {
                let (kind, target, monitor) =
                    (self.plan.kind, self.plan.expected, self.plan.monitor.rect);
                let picture = self.picture("overlay");
                self.mouse = Some(thread::spawn(move || {
                    pick_with_mouse(kind, target, picture, monitor);
                }));
                self.next();
            }
            2 => {
                if self.mouse.as_ref().is_some_and(JoinHandle::is_finished) && !app.is_picking() {
                    self.next();
                } else if self.waited(10_000) {
                    bail!("고르기가 10초 안에 끝나지 않았습니다");
                }
            }
            3 if self.waited(2000) => {
                self.insert("picked", compare(Some(app.region()), self.plan.expected));
                if self.plan.kind == Kind::Window {
                    self.insert(
                        "marker_window",
                        json!(screen::window_rect(self.plan.marker).map(rect_json)),
                    );
                }
                self.insert("ready", placement(app, &self.plan));
                shot(self.plan.monitor.rect, &self.picture("ready"))?;
                app.bar_action(BarAction::Record);
                self.recording = app.recording_dir().map(Path::to_path_buf);
                // 커서는 녹화에 담기므로 표식을 가리지 않는 가운데에 둔다.
                let region = app.region();
                input::move_cursor(region.x + region.width / 2, region.y + region.height / 2);
                self.next();
            }
            4 if self.waited(1500) => {
                self.insert("recording", placement(app, &self.plan));
                shot(self.plan.monitor.rect, &self.picture("recording"))?;
                app.bar_action(BarAction::Stop);
                self.next();
            }
            5 if self.waited(1000) => {
                let dir = self.recording.as_deref().context("녹화 폴더가 없습니다")?;
                self.insert("first_frame", first_frame(&self.plan, dir)?);
                self.finish(app);
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(&mut self, app: &mut QuickCam) {
        self.step = DONE;
        app.discard_and_close();
    }
}

impl Drive for DisplayScript {
    fn advance(&mut self, app: &mut QuickCam) {
        if self.step == DONE {
            return;
        }
        app.context()
            .request_repaint_after(Duration::from_millis(50));
        if let Err(error) = self.drive(app) {
            self.insert("error", json!(format!("{error:#}")));
            self.finish(app);
        }
    }

    fn finished(&self) -> bool {
        self.step == DONE
    }
}

pub fn run(
    folder: &Path,
    name: &str,
    monitor: &str,
    kind: &str,
    report: &mut Report,
) -> Result<()> {
    let primary = monitor == "primary";
    let monitor = screen::monitors()
        .into_iter()
        .find(|candidate| candidate.primary == primary)
        .context("그 모니터가 없습니다")?;
    let kind = match kind {
        "region" => Kind::Region,
        "window" => Kind::Window,
        other => bail!("모르는 고르기: {other}"),
    };
    report.insert("monitor".into(), rect_json(monitor.rect));
    report.insert("scale".into(), json!(monitor.scale));
    report.insert(
        "monitors".into(),
        json!(
            screen::monitors()
                .iter()
                .map(|m| json!({
                    "rect": rect_json(m.rect),
                    "scale": m.scale,
                    "primary": m.primary,
                }))
                .collect::<Vec<_>>()
        ),
    );

    let area = Rect {
        x: monitor.rect.x + 260,
        y: monitor.rect.y + 220,
        width: 640 + 2 * MARKER_MARGIN,
        height: 400 + 2 * MARKER_MARGIN,
    };
    let _marker = Testbed::spawn("markers", area, &[TITLE])?;
    thread::sleep(Duration::from_secs(2));
    let window = screen::pickable_windows()
        .into_iter()
        .find(|window| window.title == TITLE)
        .context("표식 창을 찾지 못했습니다")?;
    report.insert("marker_rect".into(), rect_json(window.rect));
    let expected = match kind {
        Kind::Region => inflate(area, -MARKER_MARGIN),
        Kind::Window => area,
    };

    let results = Arc::new(Mutex::new(Report::new()));
    let script = DisplayScript {
        plan: Plan {
            folder: folder.to_owned(),
            name: name.to_owned(),
            kind,
            monitor,
            marker: window.hwnd,
            expected,
        },
        results: results.clone(),
        step: 0,
        since: Instant::now(),
        mouse: None,
        recording: None,
    };
    let launched = crate::launch(Some(Box::new(script)));
    let results = std::mem::take(&mut *results.lock().expect("results"));
    report.extend(results);
    launched?;
    if !report.contains_key("first_frame") {
        bail!("측정이 끝까지 가지 못했습니다");
    }
    Ok(())
}
