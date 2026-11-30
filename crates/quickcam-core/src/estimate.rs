//! 저장하기 전에 보여 줄 크기와, 인코더에 넘길 크기와 비트레이트.

use std::path::Path;

use anyhow::Result;

use crate::Quality;
use crate::gif_export::{delta_frame, new_encoder};
use crate::plan::SavePlan;
use crate::project::Project;

pub const MP4_AUDIO_BITRATE: u32 = 192_000;
/// H.264 인코더가 받는 가장 짧은 변. 이보다 작으면 생성이 실패한다.
const MP4_MIN_SIDE: u32 = 64;
const GIF_SAMPLES: usize = 5;

/// H.264가 받도록 짝수로 줄이고, 너무 작으면 늘린다(남는 곳은 검게 채운다).
pub fn mp4_dimensions(width: u32, height: u32) -> (u32, u32) {
    (
        (width & !1).max(MP4_MIN_SIDE),
        (height & !1).max(MP4_MIN_SIDE),
    )
}

pub fn mp4_video_bitrate(width: u32, height: u32, fps: u32, quality: Quality) -> u32 {
    // 작은 영역은 하한에 걸린다. 하한도 화질마다 달라야 화질을 바꾼 효과가 남는다.
    let (bits_per_pixel, floor) = match quality {
        Quality::High => (0.15, 800_000.0),
        Quality::Medium => (0.08, 500_000.0),
        Quality::Low => (0.04, 300_000.0),
    };
    let rate = f64::from(width) * f64::from(height) * f64::from(fps) * bits_per_pixel;
    rate.clamp(floor, 60_000_000.0) as u32
}

pub fn mp4_bytes(project: &Project, quality: Quality) -> u64 {
    let (width, height) = project.output_size();
    let (width, height) = mp4_dimensions(width, height);
    let mut bitrate = u64::from(mp4_video_bitrate(width, height, project.fps, quality));
    if project.audio.is_some() {
        bitrate += u64::from(MP4_AUDIO_BITRATE);
    }
    bitrate * SavePlan::new(project).total_us / 8_000_000
}

/// 표본 프레임 몇 장을 실제로 인코딩해 전체로 환산한다.
pub fn gif_bytes(dir: &Path, project: &Project, quality: Quality) -> Result<u64> {
    let count = project.frames.len();
    if count == 0 {
        return Ok(0);
    }
    let mut encoder = new_encoder(Vec::new(), project)?;
    let first = project.read_frame(dir, 0)?;
    encoder.write_frame(&delta_frame(project, None, &first, quality, 2)?)?;
    let first_bytes = encoder.get_ref().len() as u64;
    let rest = count - 1;
    let samples = rest.min(GIF_SAMPLES);
    for sample in 0..samples {
        let index = 1 + sample * rest / samples;
        let previous = project.read_frame(dir, index - 1)?;
        let current = project.read_frame(dir, index)?;
        encoder.write_frame(&delta_frame(
            project,
            Some(&previous),
            &current,
            quality,
            2,
        )?)?;
    }
    let sampled = encoder.get_ref().len() as u64 - first_bytes;
    Ok(first_bytes
        + (sampled * rest as u64)
            .checked_div(samples as u64)
            .unwrap_or(0))
}
