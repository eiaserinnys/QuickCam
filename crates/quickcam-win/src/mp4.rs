//! Media Foundation(H.264와 AAC)으로 mp4를 쓴다.

use std::path::Path;

use anyhow::{Result, anyhow};
use quickcam_core::Quality;
use quickcam_core::estimate::{MP4_AUDIO_BITRATE, mp4_dimensions, mp4_video_bitrate};
use quickcam_core::plan::SavePlan;
use quickcam_core::project::Project;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
    VideoSettingsSubType,
};

/// 호출하는 스레드를 WinRT에 올리므로 화면 스레드가 아닌 곳에서 부른다.
pub fn save_mp4(
    dir: &Path,
    project: &Project,
    quality: Quality,
    out: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    // 이미 올라간 스레드면 실패하며, 그대로 쓰면 된다.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let result = encode(dir, project, quality, out, progress);
    if result.is_err() {
        let _ = std::fs::remove_file(out);
    }
    result
}

fn encode(
    dir: &Path,
    project: &Project,
    quality: Quality,
    out: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    let plan = SavePlan::new(project);
    let sound = project.read_audio(dir)?;
    let source = project.output_size();
    let (width, height) = mp4_dimensions(source.0, source.1);
    let audio = match &project.audio {
        Some(audio) => AudioSettingsBuilder::new()
            .sample_rate(audio.sample_rate)
            .channel_count(u32::from(audio.channels))
            .bit_per_sample(16)
            .bitrate(MP4_AUDIO_BITRATE),
        None => AudioSettingsBuilder::new().disabled(true),
    };
    let mut encoder = VideoEncoder::new(
        VideoSettingsBuilder::new(width, height)
            .sub_type(VideoSettingsSubType::H264)
            .frame_rate(project.fps)
            .bitrate(mp4_video_bitrate(width, height, project.fps, quality)),
        audio,
        ContainerSettingsBuilder::new(),
        out,
    )
    .map_err(|error| anyhow!("mp4 인코더를 열지 못했습니다: {error}"))?;

    // 인코더의 시각 단위는 100ns다.
    let interval = 1_000_000 / u64::from(project.fps.max(1));
    let total = plan.frames.len();
    for (index, planned) in plan.frames.iter().enumerate() {
        progress(index, total);
        let rgb = project.read_frame(dir, planned.source)?;
        let picture = bgra_bottom_up(
            &rgb,
            (source.0 as usize, source.1 as usize),
            (width as usize, height as usize),
        );
        let start = planned.start_us;
        let end = start + planned.duration_us;
        encoder.send_frame_buffer(&picture, start as i64 * 10)?;
        // Media Foundation은 다음 표본까지의 틈을 다음 그림으로 메우고, 마지막 표본의
        // 길이는 FPS로만 안다. 긴 프레임과 마지막 프레임은 끝 직전에 한 번 더 보낸다.
        let last = index + 1 == total;
        if planned.duration_us > interval * if last { 1 } else { 2 } {
            encoder.send_frame_buffer(&picture, (end - interval) as i64 * 10)?;
        }
        let samples = plan.frame_audio(project, index, &sound);
        if !samples.is_empty() {
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            encoder.send_audio_buffer(&bytes, 0)?;
        }
    }
    encoder.finish()?;
    progress(total, total);
    Ok(())
}

/// 버퍼 입력은 BGRA이고 아래 줄부터다. 크기가 다르면 왼쪽 위를 맞추고 남는 곳은 검게 둔다.
fn bgra_bottom_up(rgb: &[u8], source: (usize, usize), target: (usize, usize)) -> Vec<u8> {
    let mut out = [0, 0, 0, 255].repeat(target.0 * target.1);
    let columns = source.0.min(target.0);
    for y in 0..source.1.min(target.1) {
        let from = &rgb[y * source.0 * 3..(y * source.0 + columns) * 3];
        let row = (target.1 - 1 - y) * target.0 * 4;
        for (to, from) in out[row..row + columns * 4]
            .chunks_exact_mut(4)
            .zip(from.chunks_exact(3))
        {
            to[..3].copy_from_slice(&[from[2], from[1], from[0]]);
        }
    }
    out
}
