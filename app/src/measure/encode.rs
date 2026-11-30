//! 큰 크기의 합성 프로젝트를 앱의 mp4 저장으로 써 보고, CPU 인코더가 여는지 남긴다.

use std::f32::consts::TAU;
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use quickcam_core::Quality;
use quickcam_core::audio::AudioFormat;
use quickcam_core::inspect;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::{Project, ProjectWriter};
use quickcam_win::mp4;
use serde_json::json;

use super::Report;

const FPS: u32 = 30;
const FRAMES: u64 = 6;
const FRAME_US: u64 = 500_000;
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u16 = 2;

/// 어두운 화면과 밝은 화면이 번갈아 나와, 저장한 파일에서 화면 변화를 셀 수 있다.
fn synthesize(work: &Path, width: u32, height: u32) -> Result<Project> {
    let mut writer = ProjectWriter::create(work, width, height, FPS)?;
    let bytes = width as usize * height as usize * 3;
    for index in 0..FRAMES {
        let level = if index % 2 == 0 { 30 } else { 225 };
        writer.add_frame(index * FRAME_US, &vec![level; bytes])?;
    }
    let end_us = FRAMES * FRAME_US;
    let format = AudioFormat {
        sample_rate: SAMPLE_RATE,
        channels: CHANNELS,
    };
    let samples: Vec<i16> = (0..format.frames_at(end_us))
        .flat_map(|frame| {
            let phase = frame as f32 * 440.0 / SAMPLE_RATE as f32;
            [((phase * TAU).sin() * 8_000.0) as i16; CHANNELS as usize]
        })
        .collect();
    writer.finish(end_us, Some((format, &samples)))
}

pub fn run(folder: &Path, width: u32, height: u32, report: &mut Report) -> Result<()> {
    let work = folder.join(format!("encode-{width}x{height}-project"));
    let project = synthesize(&work, width, height)?;
    report.insert(
        "project_ms".into(),
        json!(SavePlan::new(&project).total_us / 1000),
    );
    report.insert("flashes".into(), json!(FRAMES / 2));

    let path = folder.join(format!("encode-{width}x{height}.mp4"));
    let started = Instant::now();
    let saved = mp4::save_mp4(&work, &project, Quality::High, &path, &mut |_, _| {});
    report.insert(
        "save_ms".into(),
        json!(started.elapsed().as_millis() as u64),
    );
    report.insert("saved".into(), json!(saved.is_ok()));
    fs::remove_dir_all(work)?;
    saved?;
    let info = inspect::mp4(&path)?;
    report.insert(
        "mp4".into(),
        json!({
            "bytes": fs::metadata(&path)?.len(),
            "duration_ms": info.duration_ms,
            "video_ms": info.video_ms,
            "audio_ms": info.audio_ms,
            "size": info.size,
        }),
    );
    Ok(())
}
