//! 번쩍임과 시험음을 같은 때에 내는 창을 PC 소리를 켜고 녹화해 mp4로 저장한다.
//! 첫 소리 2초 전에 녹화를 시작하고, 첫 소리를 기준으로 3.5초에 일시정지, 5.5초에 계속,
//! 11.5초에 정지한다(녹화 길이 약 10초에 시작하는 데 걸린 시간을 더한 만큼).

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{Result, ensure};
use quickcam_core::Quality;
use quickcam_core::clock::RecordingClock;
use quickcam_core::inspect;
use quickcam_core::plan::SavePlan;
use quickcam_win::testbed::{Tone, now_us};
use quickcam_win::{AudioStatus, Recorder, Rect, Target, input, mp4, screen};
use serde_json::{Value, json};

use super::{Report, Testbed, rect_json};

const FPS: u32 = 30;
const TONES: u64 = 12;
pub const TONE_LENGTH_US: u64 = 100_000;

/// 1초 간격. 순서를 주파수로 알아볼 수 있게 소리마다 높이가 다르다.
pub fn tones(first_us: u64) -> Vec<Tone> {
    (0..TONES)
        .map(|index| Tone {
            at_us: first_us + index * 1_000_000,
            frequency: 500.0 + 150.0 * index as f32,
        })
        .collect()
}

fn wait_until(at_us: u64) {
    while now_us() < at_us {
        thread::sleep(Duration::from_millis(1));
    }
}

pub fn run(folder: &Path, report: &mut Report) -> Result<()> {
    let monitor = screen::primary_monitor()?;
    let region = Rect {
        x: monitor.rect.x + 320,
        y: monitor.rect.y + 200,
        width: 640,
        height: 360,
    };
    report.insert("region".into(), rect_json(region));
    input::move_cursor(monitor.rect.x + 40, monitor.rect.y + 40);
    let first_us = now_us() + 3_500_000;
    let log = folder.join("sound-flashes.json");
    let child = Testbed::spawn(
        "flash",
        region,
        &[&first_us.to_string(), &log.to_string_lossy()],
    )?;

    let work = folder.join("sound-project");
    wait_until(first_us - 2_000_000);
    let call_us = now_us();
    let recorder = Recorder::start(Target::Region(region), FPS, true, &work)?;
    let returned_us = now_us();
    // 녹화 시계의 시작. 화면은 시작 호출이 돌아올 무렵에야 들어오므로, 돌아온 때 시계가
    // 이미 간 만큼이 영상 첫머리에서 소리보다 늦게 찍힌 그림이 멈춰 있는 시간이다.
    let lead = recorder.elapsed();
    let start_us = returned_us - lead.as_micros() as u64;
    report.insert(
        "start_call_ms".into(),
        json!((returned_us - call_us) / 1000),
    );
    report.insert(
        "lead_before_picture_ms".into(),
        json!(lead.as_millis() as u64),
    );
    wait_until(first_us + 3_500_000);
    let pause_us = now_us();
    recorder.pause();
    wait_until(first_us + 5_500_000);
    let resume_us = now_us();
    recorder.resume();
    wait_until(first_us + 11_500_000);
    let stop_us = now_us();
    let recorded = recorder.stop()?;
    child.wait()?;

    let project = recorded.project;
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
                "file": audio.file,
            }),
            (AudioStatus::Unavailable(reason), _) => {
                json!({ "status": "unavailable", "reason": reason })
            }
            _ => json!({ "status": "off" }),
        },
    );

    // 녹화 시계에서 각 소리가 있어야 할 자리.
    let mut clock = RecordingClock::new(start_us);
    clock.pause(pause_us);
    clock.resume(resume_us);
    let source: Value = serde_json::from_slice(&fs::read(&log)?)?;
    let painted: Vec<u64> = serde_json::from_value(source["painted_us"].clone())?;
    report.insert("source".into(), source);
    let schedule: Vec<Value> = tones(first_us)
        .iter()
        .zip(&painted)
        .map(|(tone, &painted_us)| {
            json!({
                "frequency": tone.frequency,
                "paused": !clock.is_live_at(tone.at_us),
                "expected_ms": clock.position_us(tone.at_us) as f64 / 1000.0,
                // 시험 창이 번쩍임을 실제로 그린 때와 소리를 낸 때의 차이.
                "source_flash_minus_tone_ms": (painted_us as f64 - tone.at_us as f64) / 1000.0,
            })
        })
        .collect();
    report.insert("tones".into(), Value::Array(schedule));
    report.insert(
        "recorded_ms".into(),
        json!(SavePlan::new(&project).total_us / 1000),
    );
    report.insert("frames".into(), json!(project.frames.len()));
    ensure!(!project.frames.is_empty(), "프레임이 없습니다");

    // 저장하기 전 프로젝트에서 번쩍임이 시작한 시각. 어긋남이 어디서 생기는지 가른다.
    let mut flashes = Vec::new();
    let mut bright = false;
    for (index, frame) in project.frames.iter().enumerate() {
        let rgb = project.read_frame(&work, index)?;
        let mean = rgb.iter().map(|&value| u64::from(value)).sum::<u64>() / rgb.len().max(1) as u64;
        if mean > 128 && !bright {
            if flashes.is_empty() {
                image::save_buffer(
                    folder.join("sound-flash-frame.png"),
                    &rgb,
                    project.width,
                    project.height,
                    image::ExtendedColorType::Rgb8,
                )?;
            }
            flashes.push(frame.time_us as f64 / 1000.0);
        }
        bright = mean > 128;
    }
    report.insert("project_flash_ms".into(), json!(flashes));

    let path = folder.join("sound.mp4");
    mp4::save_mp4(&work, &project, Quality::High, &path, &mut |_, _| {})?;
    let info = inspect::mp4(&path)?;
    report.insert(
        "mp4".into(),
        json!({
            "duration_ms": info.duration_ms,
            "video_ms": info.video_ms,
            "audio_ms": info.audio_ms,
        }),
    );
    report.insert(
        "timeline_ms".into(),
        json!({
            "pause": (pause_us - start_us) / 1000,
            "resume": (resume_us - start_us) / 1000,
            "stop": (stop_us - start_us) / 1000,
        }),
    );
    Ok(())
}
