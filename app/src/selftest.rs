//! 창 없이 녹화, 편집, 저장을 끝까지 돌리고 `report.json`을 쓴다.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use quickcam_core::Quality;
use quickcam_core::edit::EditHistory;
use quickcam_core::estimate::mp4_dimensions;
use quickcam_core::gif_export::save_gif;
use quickcam_core::inspect;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::{AudioMeta, Crop, Project};
use quickcam_win::{AudioStatus, Recorder, Rect, Target, input, mp4, screen};
use serde_json::{Value, json};

const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;
const FPS: u32 = 15;

pub fn run(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    let mut report = serde_json::Map::new();
    let result = record_and_save(folder, &mut report);
    if let Err(error) = &result {
        report.insert("error".into(), json!(format!("{error:#}")));
    }
    fs::write(
        folder.join("report.json"),
        serde_json::to_vec_pretty(&Value::Object(report))?,
    )?;
    result
}

/// 커서를 영역 안에서 움직여 화면에 변화를 만든다.
fn stir(origin: Rect, duration: Duration) {
    let started = Instant::now();
    let mut step = 0;
    while started.elapsed() < duration {
        step = (step + 7) % 200;
        input::move_cursor(origin.x + 40 + step, origin.y + 20 + step);
        thread::sleep(Duration::from_millis(40));
    }
}

fn record_and_save(folder: &Path, report: &mut serde_json::Map<String, Value>) -> Result<()> {
    let monitor = screen::primary_monitor()?;
    let region = Rect {
        x: monitor.rect.x,
        y: monitor.rect.y,
        width: WIDTH,
        height: HEIGHT,
    };
    let work = folder.join("project");
    let recorder = Recorder::start(Target::Region(region), FPS, true, &work)?;
    stir(region, Duration::from_secs(1));
    recorder.pause();
    thread::sleep(Duration::from_millis(500));
    recorder.resume();
    stir(region, Duration::from_secs(1));
    let recorded = recorder.stop()?;

    let project = recorded.project;
    let total_ms = SavePlan::new(&project).total_us / 1000;
    report.insert("size".into(), json!([project.width, project.height]));
    report.insert("fps".into(), json!(project.fps));
    report.insert("frames".into(), json!(project.frames.len()));
    report.insert("recorded_ms".into(), json!(total_ms));
    report.insert("paused_ms".into(), json!(500));
    let sound = project.read_audio(&work)?;
    report.insert(
        "audio".into(),
        match (&recorded.audio, &project.audio) {
            (AudioStatus::Recorded, Some(audio)) => json!({
                "status": "recorded",
                "sample_rate": audio.sample_rate,
                "channels": audio.channels,
                "duration_ms": sound.len() as u64 / u64::from(audio.channels)
                    * 1000 / u64::from(audio.sample_rate),
                "peak": sound.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0),
            }),
            (AudioStatus::Unavailable(reason), _) => {
                json!({ "status": "unavailable", "reason": reason })
            }
            _ => json!({ "status": "off" }),
        },
    );
    ensure!(!project.frames.is_empty(), "프레임이 없습니다");

    // 소리는 녹화 시계를 따라가므로 편집 전 길이만큼 만든다.
    let recorded_us = project
        .frames
        .last()
        .map_or(0, |frame| frame.time_us + frame.span_us);
    let project = edit(project, report)?;

    let mut files = serde_json::Map::new();
    let gif = folder.join("selftest.gif");
    save_gif(&work, &project, Quality::Medium, &gif, &mut |_, _| {})?;
    let info = inspect::gif(&gif)?;
    files.insert(
        "gif".into(),
        json!({
            "bytes": fs::metadata(&gif)?.len(),
            "duration_ms": info.duration_ms,
            "frames": info.frames,
            "size": [info.size.0, info.size.1],
        }),
    );
    report.insert("files".into(), Value::Object(files.clone()));

    save_mp4(folder, "mp4", &work, &project, &mut files, report)?;
    // 러너처럼 소리 장치가 없는 곳에서도 AAC 길을 확인한다.
    if project.audio.is_none() {
        let tone = with_tone(&work, &project, recorded_us)?;
        save_mp4(
            folder,
            "mp4_synthetic_audio",
            &work,
            &tone,
            &mut files,
            report,
        )?;
    }
    Ok(())
}

fn save_mp4(
    folder: &Path,
    name: &str,
    work: &Path,
    project: &Project,
    files: &mut serde_json::Map<String, Value>,
    report: &mut serde_json::Map<String, Value>,
) -> Result<()> {
    let path = folder.join(format!("{name}.mp4"));
    mp4::save_mp4(work, project, Quality::Medium, &path, &mut |_, _| {})?;
    let info = inspect::mp4(&path)?;
    files.insert(
        name.into(),
        json!({
            "bytes": fs::metadata(&path)?.len(),
            "duration_ms": info.duration_ms,
            "video_ms": info.video_ms,
            "audio_ms": info.audio_ms,
            "size": info.size.map(|(width, height)| [width, height]),
        }),
    );
    report.insert("files".into(), Value::Object(files.clone()));
    ensure!(info.duration_ms > 0, "{name}의 길이가 0입니다");
    ensure!(
        project.audio.is_none() || info.audio_ms.is_some_and(|ms| ms > 0),
        "{name}에 소리 트랙이 없습니다"
    );
    Ok(())
}

/// 편집 모델로 3장 지우고, 1장의 지연을 두 배로 하고, 가운데를 자른다.
fn edit(mut project: Project, report: &mut serde_json::Map<String, Value>) -> Result<Project> {
    let before = project.frames.len();
    ensure!(before > 4, "편집할 프레임이 모자랍니다: {before}장");
    let mut history = EditHistory::default();
    history.remove(&mut project, &BTreeSet::from([1, 2, 3]));
    let delay = project.frames[1].delay_ms * 2;
    history.set_delay(&mut project, &BTreeSet::from([1]), delay);
    // 홀수 크기를 골라 mp4의 짝수 맞춤까지 확인한다.
    let (width, height) = (project.width / 2 + 1, project.height / 2 + 1);
    let crop = Crop {
        x: (project.width - width) / 2,
        y: (project.height - height) / 2,
        width,
        height,
    };
    history.set_crop(&mut project, Some(crop));
    let (width, height) = project.output_size();
    let mp4 = mp4_dimensions(width, height);
    report.insert(
        "edit".into(),
        json!({
            "frames": project.frames.len(),
            "doubled_delay_ms": project.frames[1].delay_ms,
            "planned_ms": SavePlan::new(&project).total_us / 1000,
            "output_size": [width, height],
            "mp4_size": [mp4.0, mp4.1],
        }),
    );
    Ok(project)
}

fn with_tone(work: &Path, project: &Project, recorded_us: u64) -> Result<Project> {
    let audio = AudioMeta {
        sample_rate: 48_000,
        channels: 2,
        file: "tone.pcm".into(),
    };
    let length = audio.format().frames_at(recorded_us);
    let bytes: Vec<u8> = (0..length)
        .flat_map(|i| {
            let value =
                ((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 8000.0) as i16;
            [value, value]
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    fs::write(work.join(&audio.file), bytes)?;
    Ok(Project {
        audio: Some(audio),
        ..project.clone()
    })
}
