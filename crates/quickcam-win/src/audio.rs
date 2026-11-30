//! 기본 출력 장치의 루프백으로 PC에서 들리는 소리를 받는다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use quickcam_core::audio::{AudioFormat, AudioTrack, Packet};
use quickcam_core::clock::RecordingClock;
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat, initialize_mta};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioStatus {
    Off,
    Recorded,
    /// 켰지만 받지 못했다. 까닭을 담는다.
    Unavailable(String),
}

/// 0이면 아직 녹화 중, 아니면 정지한 때(QPC 마이크로초).
pub(crate) type StopAt = Arc<AtomicU64>;

pub(crate) struct Loopback {
    thread: JoinHandle<Result<Vec<i16>>>,
    format: AudioFormat,
}

impl Loopback {
    pub(crate) fn start(clock: Arc<Mutex<RecordingClock>>, stop_at: StopAt) -> Result<Self> {
        let (ready, started) = mpsc::channel();
        let thread = thread::spawn(move || capture(&clock, &stop_at, &ready));
        match started.recv() {
            Ok(format) => Ok(Self { thread, format }),
            Err(_) => match thread.join() {
                Ok(Err(error)) => Err(error),
                _ => Err(anyhow::anyhow!("소리 받기를 시작하지 못했습니다")),
            },
        }
    }

    pub(crate) fn finish(self) -> Result<(AudioFormat, Vec<i16>)> {
        let samples = self
            .thread
            .join()
            .map_err(|_| anyhow::anyhow!("소리 받기가 중단됐습니다"))??;
        Ok((self.format, samples))
    }
}

fn capture(
    clock: &Mutex<RecordingClock>,
    stop_at: &AtomicU64,
    ready: &mpsc::Sender<AudioFormat>,
) -> Result<Vec<i16>> {
    initialize_mta().ok()?;
    let device = DeviceEnumerator::new()?
        .get_default_device(Direction::Render)
        .context("소리 출력 장치가 없습니다")?;
    let mut client = device.get_iaudioclient()?;
    let mix = client.get_mixformat()?;
    // AAC 인코더가 받는 꼴로 윈도우가 바꿔 주게 한다: 16비트, 44.1/48kHz, 2채널 이하.
    let format = AudioFormat {
        sample_rate: match mix.get_samplespersec() {
            rate @ (44_100 | 48_000) => rate,
            _ => 48_000,
        },
        channels: mix.get_nchannels().clamp(1, 2),
    };
    let wave = WaveFormat::new(
        16,
        16,
        SampleType::Int,
        format.sample_rate as usize,
        usize::from(format.channels),
        None,
    );
    client.initialize_client(
        &wave,
        Direction::Capture,
        StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: 2_000_000,
        },
        None,
    )?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    let _ = ready.send(format);

    let align = usize::from(format.channels) * 2;
    let mut track = AudioTrack::new(format);
    let mut next_time = None;
    loop {
        let stopped = stop_at.load(Ordering::Acquire);
        while let Some(frames) = reader.get_next_packet_size()?.filter(|&frames| frames > 0) {
            let mut bytes = vec![0u8; frames as usize * align];
            let (read, info) = reader.read_from_device(&mut bytes)?;
            if read == 0 {
                break;
            }
            let samples: Vec<i16> = bytes[..read as usize * align]
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            let time_us = match next_time {
                Some(time) if info.flags.timestamp_error => time,
                _ => info.timestamp / 10,
            };
            next_time = Some(time_us + u64::from(read) * 1_000_000 / u64::from(format.sample_rate));
            let clock = clock.lock().expect("clock");
            track.push(
                &clock,
                Packet {
                    time_us,
                    silent: info.flags.silent,
                    samples: &samples,
                },
            );
        }
        if stopped != 0 {
            client.stop_stream()?;
            let clock = clock.lock().expect("clock");
            return Ok(track.finish(&clock, stopped));
        }
        thread::sleep(Duration::from_millis(10));
    }
}
