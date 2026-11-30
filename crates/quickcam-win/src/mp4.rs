//! Media Foundation Sink Writer로 mp4(H.264와 AAC)를 쓴다.
//! 녹화 FPS의 칸마다 그 순간의 그림을 길이와 함께 보낸다. `WriteSample`은 인코더가 밀리면
//! 막히므로 대기 중인 그림이 쌓이지 않는다. 방식은 winshotx(MIT)의 Sink Writer를 참고했다.

use std::path::Path;

use anyhow::{Context as _, Result};
use quickcam_core::Quality;
use quickcam_core::audio::AudioFormat;
use quickcam_core::estimate::{MP4_AUDIO_BITRATE, mp4_dimensions, mp4_video_bitrate};
use quickcam_core::plan::SavePlan;
use quickcam_core::project::Project;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSinkWriter, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_TRANSCODE_CONTAINERTYPE, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown,
    MFStartup, MFTranscodeContainerType_MPEG4, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive, eAVEncH264VProfile_Main,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{GUID, HSTRING};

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
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
        .context("Media Foundation을 열지 못했습니다")?;
    let result = encode(dir, project, quality, out, progress);
    let _ = unsafe { MFShutdown() };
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
    let fps = u64::from(project.fps.max(1));
    let format = project.audio.as_ref().map(|audio| audio.format());
    let video = Video {
        width,
        height,
        fps: project.fps.max(1),
        bitrate: mp4_video_bitrate(width, height, project.fps, quality),
    };
    // 그래픽 카드의 인코더가 받지 않으면 윈도우의 CPU 인코더로 쓴다.
    let writer = Writer::open(out, video, format, true)
        .or_else(|_| Writer::open(out, video, format, false))
        .context("mp4 인코더를 열지 못했습니다")?;

    let slots = ((plan.total_us * fps + 500_000) / 1_000_000).max(1);
    let mut shown = 0;
    let mut picture: Option<(usize, IMFMediaBuffer)> = None;
    // 아직 쓰지 않은 소리. `queued`는 여기까지 담은 출력 프레임 수다.
    let mut pending: Vec<i16> = Vec::new();
    let mut queued = 0;
    let mut written = 0;
    for slot in 0..slots {
        // 칸의 가운데에서 보이는 프레임을 고른다.
        let middle = (2 * slot + 1) * 500_000 / fps;
        while plan
            .frames
            .get(shown + 1)
            .is_some_and(|next| next.start_us <= middle)
        {
            shown += 1;
        }
        let buffer = match &picture {
            Some((index, buffer)) if *index == shown => buffer.clone(),
            _ => {
                let rgb = project.read_frame(dir, plan.frames[shown].source)?;
                let pixels = bgra_bottom_up(
                    &rgb,
                    (source.0 as usize, source.1 as usize),
                    (width as usize, height as usize),
                );
                let buffer = media_buffer(&pixels)?;
                picture = Some((shown, buffer.clone()));
                buffer
            }
        };
        progress(slot as usize, slots as usize);
        let time = |slot: u64| (slot * 10_000_000 / fps) as i64;
        writer.write(
            writer.video,
            &buffer,
            time(slot),
            time(slot + 1) - time(slot),
        )?;

        // 소리는 그림과 같은 만큼씩 번갈아 써야 Sink Writer가 한쪽을 기다리며 막히지 않는다.
        if let (Some(format), Some(stream)) = (format, writer.audio) {
            let end_us = (slot + 1) * 1_000_000 / fps;
            while plan
                .frames
                .get(queued)
                .is_some_and(|frame| frame.start_us < end_us)
            {
                pending.extend(plan.frame_audio(project, queued, &sound));
                queued += 1;
            }
            let until = if slot + 1 == slots {
                usize::MAX
            } else {
                format.frames_at(end_us)
            };
            written += writer.write_audio(stream, format, &mut pending, written, until)?;
        }
    }
    unsafe { writer.sink.Finalize() }.context("mp4를 마무리하지 못했습니다")?;
    progress(slots as usize, slots as usize);
    Ok(())
}

#[derive(Clone, Copy)]
struct Video {
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
}

struct Writer {
    sink: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

fn media_type(major: &GUID, subtype: &GUID, values: &[(GUID, u32)]) -> Result<IMFMediaType> {
    unsafe {
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        media.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        for (key, value) in values {
            media.SetUINT32(key, *value)?;
        }
        Ok(media)
    }
}

fn video_type(subtype: &GUID, video: Video, values: &[(GUID, u32)]) -> Result<IMFMediaType> {
    let media = media_type(&MFMediaType_Video, subtype, values)?;
    unsafe {
        media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        media.SetUINT64(&MF_MT_FRAME_SIZE, pair(video.width, video.height))?;
        media.SetUINT64(&MF_MT_FRAME_RATE, pair(video.fps, 1))?;
        media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    }
    Ok(media)
}

impl Writer {
    fn open(out: &Path, video: Video, audio: Option<AudioFormat>, hardware: bool) -> Result<Self> {
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 2)?;
            let attributes = attributes.context("속성을 만들지 못했습니다")?;
            attributes.SetUINT32(
                &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                u32::from(hardware),
            )?;
            attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let sink = MFCreateSinkWriterFromURL(&HSTRING::from(out), None, &attributes)?;

            let encoded = video_type(
                &MFVideoFormat_H264,
                video,
                &[
                    (MF_MT_AVG_BITRATE, video.bitrate),
                    (MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32),
                ],
            )?;
            let video_stream = sink.AddStream(&encoded)?;
            // 입력은 BGRA이고 아래 줄부터라 stride가 음수다.
            let stride = -(video.width as i32 * 4);
            let raw = video_type(
                &MFVideoFormat_RGB32,
                video,
                &[(MF_MT_DEFAULT_STRIDE, stride as u32)],
            )?;
            sink.SetInputMediaType(video_stream, &raw, None)?;

            let audio_stream = match audio {
                Some(format) => {
                    let channels = u32::from(format.channels);
                    let common = [
                        (MF_MT_AUDIO_SAMPLES_PER_SECOND, format.sample_rate),
                        (MF_MT_AUDIO_NUM_CHANNELS, channels),
                        (MF_MT_AUDIO_BITS_PER_SAMPLE, 16),
                    ];
                    let encoded = media_type(&MFMediaType_Audio, &MFAudioFormat_AAC, &common)?;
                    encoded.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MP4_AUDIO_BITRATE / 8)?;
                    let stream = sink.AddStream(&encoded)?;
                    let raw = media_type(&MFMediaType_Audio, &MFAudioFormat_PCM, &common)?;
                    raw.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
                    raw.SetUINT32(
                        &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                        format.sample_rate * channels * 2,
                    )?;
                    sink.SetInputMediaType(stream, &raw, None)?;
                    Some(stream)
                }
                None => None,
            };
            sink.BeginWriting()?;
            Ok(Self {
                sink,
                video: video_stream,
                audio: audio_stream,
            })
        }
    }

    /// 시각과 길이는 100ns 단위다.
    fn write(&self, stream: u32, buffer: &IMFMediaBuffer, time: i64, duration: i64) -> Result<()> {
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(duration)?;
            self.sink.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    /// `pending`에서 출력 프레임 `until`까지 쓰고, 쓴 프레임 수를 돌려준다.
    fn write_audio(
        &self,
        stream: u32,
        format: AudioFormat,
        pending: &mut Vec<i16>,
        written: usize,
        until: usize,
    ) -> Result<usize> {
        let channels = usize::from(format.channels);
        let frames = until.saturating_sub(written).min(pending.len() / channels);
        if frames == 0 {
            return Ok(0);
        }
        let bytes: Vec<u8> = pending
            .drain(..frames * channels)
            .flat_map(i16::to_le_bytes)
            .collect();
        let time =
            |frame: usize| (frame as u64 * 10_000_000 / u64::from(format.sample_rate)) as i64;
        self.write(
            stream,
            &media_buffer(&bytes)?,
            time(written),
            time(written + frames) - time(written),
        )?;
        Ok(frames)
    }
}

fn media_buffer(bytes: &[u8]) -> Result<IMFMediaBuffer> {
    let length = u32::try_from(bytes.len())?;
    unsafe {
        let buffer = MFCreateMemoryBuffer(length)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(length)?;
        Ok(buffer)
    }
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
