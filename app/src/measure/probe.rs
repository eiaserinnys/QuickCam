//! 임시: mp4 저장이 화면 변화를 빠뜨리는 조건을 가른다.

use std::path::Path;

use anyhow::Result;
use quickcam_core::Quality;
use quickcam_core::project::{AudioMeta, FrameEntry, Project, ProjectWriter};
use quickcam_win::mp4;

pub fn run(folder: &Path) -> Result<()> {
    std::fs::write(
        folder.join("loopback.txt"),
        quickcam_win::testbed::probe_loopback()?,
    )?;
    let work = folder.join("probe-project");
    let mut writer = ProjectWriter::create(&work, 640, 360, 30)?;
    let black = vec![0u8; 640 * 360 * 3];
    let white = vec![255u8; 640 * 360 * 3];
    for second in 0..10u64 {
        writer.add_frame(second * 1_000_000, &black)?;
        writer.add_frame(second * 1_000_000 + 500_000, &white)?;
        writer.add_frame(second * 1_000_000 + 600_000, &black)?;
    }
    let format = quickcam_core::audio::AudioFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let samples: Vec<i16> = (0..960_000).map(|i| ((i % 96) * 100) as i16).collect();
    let project = writer.finish(10_000_000, Some((format, &samples)))?;
    let save = |name: &str, project: &Project| {
        mp4::save_mp4(
            &work,
            project,
            Quality::High,
            &folder.join(format!("probe-{name}.mp4")),
            &mut |_, _| {},
        )
    };
    save("audio", &project)?;
    save(
        "silent",
        &Project {
            audio: None::<AudioMeta>,
            ..project.clone()
        },
    )?;
    let mut dense = project.clone();
    dense.frames = project
        .frames
        .iter()
        .flat_map(|frame| {
            let count = (frame.span_us + 16_000) / 33_333;
            let count = count.max(1);
            (0..count).map(move |index| {
                let span_us = frame.span_us / count;
                FrameEntry {
                    file: frame.file.clone(),
                    time_us: frame.time_us + index * span_us,
                    span_us,
                    delay_ms: FrameEntry::recorded_delay_ms(span_us),
                }
            })
        })
        .collect();
    save("dense", &dense)?;
    Ok(())
}
