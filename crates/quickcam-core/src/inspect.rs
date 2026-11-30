//! 저장한 파일을 다시 읽어 길이와 트랙을 확인한다.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result};

#[derive(Clone, Copy, Debug, Default)]
pub struct Mp4Info {
    pub duration_ms: u64,
    pub video_ms: Option<u64>,
    pub audio_ms: Option<u64>,
}

pub fn mp4(path: &Path) -> Result<Mp4Info> {
    let bytes = std::fs::read(path)?;
    let movie = child(&bytes, b"moov").context("moov 상자가 없습니다")?;
    let mut info = Mp4Info {
        duration_ms: duration_ms(child(movie, b"mvhd").context("mvhd 상자가 없습니다")?)?,
        ..Mp4Info::default()
    };
    for (kind, track) in boxes(movie) {
        if kind != b"trak" {
            continue;
        }
        let Some(media) = child(track, b"mdia") else {
            continue;
        };
        let handler = child(media, b"hdlr").and_then(|data| data.get(8..12));
        let length = child(media, b"mdhd").map(duration_ms).transpose()?;
        match handler {
            Some(b"vide") => info.video_ms = length,
            Some(b"soun") => info.audio_ms = length,
            _ => {}
        }
    }
    Ok(info)
}

/// 프레임 수와 길이(ms).
pub fn gif(path: &Path) -> Result<(usize, u64)> {
    let mut decoder = ::gif::DecodeOptions::new().read_info(BufReader::new(File::open(path)?))?;
    let mut count = 0;
    let mut centiseconds = 0;
    while let Some(frame) = decoder.read_next_frame()? {
        count += 1;
        centiseconds += u64::from(frame.delay);
    }
    Ok((count, centiseconds * 10))
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size32 = u32::from_be_bytes(data.get(0..4)?.try_into().ok()?);
        let kind = data.get(4..8)?;
        let (header, size) = match size32 {
            0 => (8, data.len()),
            1 => (
                16,
                usize::try_from(u64::from_be_bytes(data.get(8..16)?.try_into().ok()?)).ok()?,
            ),
            size => (8, size as usize),
        };
        let body = data.get(header..size)?;
        data = &data[size..];
        Some((kind, body))
    })
}

fn child<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(kind, _)| kind == name)
        .map(|(_, body)| body)
}

/// `mvhd`와 `mdhd`는 앞부분 배치가 같다.
fn duration_ms(data: &[u8]) -> Result<u64> {
    let number = |from: usize, length: usize| -> Option<u64> {
        data.get(from..from + length)
            .map(|bytes| bytes.iter().fold(0, |all, &b| all << 8 | u64::from(b)))
    };
    let (scale, duration) = if data.first() == Some(&1) {
        (number(20, 4), number(24, 8))
    } else {
        (number(12, 4), number(16, 4))
    };
    let scale = scale.filter(|&s| s > 0).context("시간 단위가 없습니다")?;
    Ok(duration.context("길이가 없습니다")? * 1000 / scale)
}
