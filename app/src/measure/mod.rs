//! `--measure`와 `--testbed`: CI 러너에서 소리와 영상의 어긋남, mp4 저장의 메모리와
//! 큰 크기, 배율과 여러 모니터의 좌표, 조작 막대 끌기를 잰다. 녹화, 고르기 덮개, 저장은 앱이 쓰는 것을 그대로 쓴다.
//! 판정은 `scripts/measure/analyze.py`가 한다.

mod display;
mod drag;
mod encode;
mod memory;
mod sound;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use quickcam_win::{Rect, testbed};
use serde_json::{Map, Value, json};

type Report = Map<String, Value>;

fn strings(arguments: Vec<OsString>) -> Vec<String> {
    arguments
        .into_iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

fn argument(arguments: &[String], index: usize) -> Result<&str> {
    arguments
        .get(index)
        .map(String::as_str)
        .context("인자가 모자랍니다")
}

pub fn run(folder: &Path, arguments: Vec<OsString>) -> Result<()> {
    fs::create_dir_all(folder)?;
    let arguments = strings(arguments);
    match argument(&arguments, 0)? {
        "sound" => finish(folder, "sound", |report| sound::run(folder, report)),
        "memory" => {
            let seconds: u64 = argument(&arguments, 1)?.parse()?;
            finish(folder, &format!("memory-{seconds}"), |report| {
                memory::run(folder, seconds, report)
            })
        }
        "encode" => {
            let width: u32 = argument(&arguments, 1)?.parse()?;
            let height: u32 = argument(&arguments, 2)?.parse()?;
            finish(folder, &format!("encode-{width}x{height}"), |report| {
                encode::run(folder, width, height, report)
            })
        }
        "display" => {
            let config = argument(&arguments, 1)?;
            let monitor = argument(&arguments, 2)?;
            let kind = argument(&arguments, 3)?;
            let name = format!("display-{config}-{monitor}-{kind}");
            finish(folder, &name, |report| {
                display::run(folder, &name, monitor, kind, report)
            })
        }
        "drag" => {
            let config = argument(&arguments, 1)?;
            let monitor = argument(&arguments, 2)?;
            let name = format!("drag-{config}-{monitor}");
            finish(folder, &name, |report| {
                drag::run(folder, &name, monitor, report)
            })
        }
        other => bail!("모르는 측정: {other}"),
    }
}

/// 중간에 실패해도 그때까지 잰 값과 까닭을 남긴다.
fn finish(
    folder: &Path,
    name: &str,
    measure: impl FnOnce(&mut Report) -> Result<()>,
) -> Result<()> {
    let mut report = Report::new();
    let result = measure(&mut report);
    if let Err(error) = &result {
        report.insert("error".into(), json!(format!("{error:#}")));
    }
    fs::write(
        folder.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&Value::Object(report))?,
    )?;
    result
}

fn area_arguments(area: Rect) -> [String; 4] {
    [area.x, area.y, area.width, area.height].map(|value| value.to_string())
}

fn rect_json(rect: Rect) -> Value {
    json!([rect.x, rect.y, rect.width, rect.height])
}

/// 시험 창을 띄운 자식 프로세스. 버리면 그 프로세스만 끝낸다.
struct Testbed(Child);

impl Testbed {
    fn spawn(scene: &str, area: Rect, rest: &[&str]) -> Result<Self> {
        let child = Command::new(std::env::current_exe()?)
            .arg("--testbed")
            .arg(scene)
            .args(area_arguments(area))
            .args(rest)
            .spawn()?;
        Ok(Self(child))
    }

    /// 스스로 끝나는 시험 창을 기다린다.
    fn wait(mut self) -> Result<()> {
        for _ in 0..300 {
            if let Some(status) = self.0.try_wait()? {
                ensure!(status.success(), "시험 창이 실패했습니다: {status}");
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        bail!("시험 창이 30초 안에 끝나지 않았습니다")
    }
}

impl Drop for Testbed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 자식 프로세스 쪽. 다른 프로세스라 고르기 덮개의 창 목록에 오르고 메모리도 따로 센다.
pub fn testbed(scene: &Path, arguments: Vec<OsString>) -> Result<()> {
    let arguments = strings(arguments);
    let number = |index: usize| -> Result<i32> { Ok(argument(&arguments, index)?.parse()?) };
    let area = Rect {
        x: number(0)?,
        y: number(1)?,
        width: number(2)?,
        height: number(3)?,
    };
    match scene.to_str() {
        Some("markers") => testbed::show_markers(area, argument(&arguments, 4)?),
        Some("pattern") => testbed::show_pattern(area),
        Some("flash") => {
            let first_us: u64 = argument(&arguments, 4)?.parse()?;
            let log = PathBuf::from(argument(&arguments, 5)?);
            let (painted, played) =
                testbed::show_flashes(area, &sound::tones(first_us), sound::TONE_LENGTH_US)?;
            let played = json!({
                "painted_us": painted,
                "device": played.device,
                "volume": played.volume,
                "muted": played.muted,
                "loud_frames": played.loud_frames,
            });
            fs::write(log, serde_json::to_vec(&played)?)?;
            Ok(())
        }
        _ => bail!("모르는 시험 창"),
    }
}
