use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::Result;
use quantette::deps::palette::{Srgb, cast};
use quantette::dither::FloydSteinberg;
use quantette::{ImageRef, PaletteSize, Pipeline, QuantizeMethod};

use crate::Quality;
use crate::plan::SavePlan;
use crate::project::Project;

/// 이보다 짧은 지연은 브라우저가 100ms로 늘려 보여 준다(GIF 지연 단위는 10ms).
const MIN_DELAY_CS: u64 = 2;

pub fn save_gif(
    dir: &Path,
    project: &Project,
    quality: Quality,
    out: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    let plan = SavePlan::new(project);
    let mut encoder = new_encoder(BufWriter::new(File::create(out)?), project)?;
    let mut previous: Option<Vec<u8>> = None;
    let mut written_cs = 0;
    let total = plan.frames.len();
    for (index, planned) in plan.frames.iter().enumerate() {
        progress(index, total);
        let end_cs = (planned.start_us + planned.duration_us + 5_000) / 10_000;
        let mut delay = end_cs.saturating_sub(written_cs);
        if delay < MIN_DELAY_CS {
            if index + 1 < total {
                continue;
            }
            delay = MIN_DELAY_CS;
        }
        written_cs += delay;
        let rgb = project.read_frame(dir, planned.source)?;
        let frame = delta_frame(project, previous.as_deref(), &rgb, quality, delay)?;
        encoder.write_frame(&frame)?;
        previous = Some(rgb);
    }
    encoder.into_inner()?.flush()?;
    progress(total, total);
    Ok(())
}

pub(crate) fn new_encoder<W: Write>(writer: W, project: &Project) -> Result<gif::Encoder<W>> {
    let (width, height) = project.output_size();
    let mut encoder =
        gif::Encoder::new(writer, u16::try_from(width)?, u16::try_from(height)?, &[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    Ok(encoder)
}

/// 앞 프레임에서 바뀐 사각형만 담고, 그 안의 그대로인 화소는 투명으로 둔다.
pub(crate) fn delta_frame(
    project: &Project,
    previous: Option<&[u8]>,
    rgb: &[u8],
    quality: Quality,
    delay_cs: u64,
) -> Result<gif::Frame<'static>> {
    let (width, height) = project.output_size();
    let (width, height) = (width as usize, height as usize);
    let changed = |x: usize, y: usize| {
        let at = (y * width + x) * 3;
        previous.is_none_or(|previous| previous[at..at + 3] != rgb[at..at + 3])
    };
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            if changed(x, y) {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right == 0 {
        (left, top, right, bottom) = (0, 0, 1, 1);
    }
    let (box_width, box_height) = (right - left, bottom - top);
    let mut area = Vec::with_capacity(box_width * box_height * 3);
    for y in top..bottom {
        area.extend_from_slice(&rgb[(y * width + left) * 3..(y * width + right) * 3]);
    }

    let (colors, method, ditherer) = match quality {
        Quality::High => (255, QuantizeMethod::kmeans(), Some(FloydSteinberg::new())),
        Quality::Medium => (128, QuantizeMethod::Wu, None),
        Quality::Low => (48, QuantizeMethod::Wu, None),
    };
    let pixels: &[Srgb<u8>] = cast::from_component_slice(&area);
    let image = ImageRef::new(box_width as u32, box_height as u32, pixels)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let indexed = Pipeline::new()
        .palette_size(PaletteSize::from_u16_clamped(colors))
        .quantize_method(method)
        .ditherer(ditherer)
        .parallel(true)
        .input_image(image)
        .output_srgb8_indexed_image();
    let (palette, mut indices) = indexed.into_parts();

    let transparent = u8::try_from(palette.len())?;
    let mut palette: Vec<u8> = cast::into_component_slice(&palette).to_vec();
    palette.extend_from_slice(&[0, 0, 0]);
    if previous.is_some() {
        for (at, index) in indices.iter_mut().enumerate() {
            if !changed(left + at % box_width, top + at / box_width) {
                *index = transparent;
            }
        }
    }

    Ok(gif::Frame {
        left: left as u16,
        top: top as u16,
        width: box_width as u16,
        height: box_height as u16,
        delay: u16::try_from(delay_cs).unwrap_or(u16::MAX),
        dispose: gif::DisposalMethod::Keep,
        transparent: previous.is_some().then_some(transparent),
        palette: Some(palette),
        buffer: indices.into(),
        ..gif::Frame::default()
    })
}
