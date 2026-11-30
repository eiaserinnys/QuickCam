//! 창이나 영역을 Windows Graphics Capture로 받아 프로젝트 폴더에 쌓는다.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use quickcam_core::clock::RecordingClock;
use quickcam_core::project::{Project, ProjectWriter};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::audio::{AudioStatus, Loopback, StopAt};
use crate::screen::{self, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Region(Rect),
    Window(isize),
}

pub struct Recorded {
    pub project: Project,
    pub audio: AudioStatus,
}

pub fn now_us() -> u64 {
    let (mut counter, mut frequency) = (0, 0);
    // 윈도우 XP부터 실패하지 않는다.
    let _ = unsafe { QueryPerformanceFrequency(&mut frequency) };
    let _ = unsafe { QueryPerformanceCounter(&mut counter) };
    (counter as u128 * 1_000_000 / frequency.max(1) as u128) as u64
}

/// 캡처 콜백이 마지막으로 받은 화면.
#[derive(Default)]
struct Latest {
    serial: u64,
    time_us: u64,
    rgb: Vec<u8>,
}

#[derive(Clone)]
struct Sink {
    latest: Arc<Mutex<Latest>>,
    closed: Arc<AtomicBool>,
    /// 모니터 안에서 잘라 낼 곳. 창 녹화면 `None`.
    crop: Option<Rect>,
    width: u32,
    height: u32,
}

struct Handler {
    sink: Sink,
    padded: Vec<u8>,
    rgb: Vec<u8>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Sink;
    type Error = anyhow::Error;

    fn new(context: Context<Sink>) -> Result<Self> {
        Ok(Self {
            sink: context.flags,
            padded: Vec::new(),
            rgb: Vec::new(),
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<()> {
        // `SystemRelativeTime`은 QPC를 100ns로 나타낸 값이라 소리 패킷과 같은 시계다.
        let time_us = u64::try_from(frame.timestamp()?.Duration).unwrap_or(0) / 10;
        let (width, height) = (self.sink.width as usize, self.sink.height as usize);
        let (frame_width, frame_height) = (frame.width(), frame.height());
        let buffer = match self.sink.crop {
            Some(crop) => {
                let x = u32::try_from(crop.x).unwrap_or(0);
                let y = u32::try_from(crop.y).unwrap_or(0);
                frame.buffer_crop(
                    x,
                    y,
                    (x + self.sink.width).min(frame_width),
                    (y + self.sink.height).min(frame_height),
                )?
            }
            None => frame.buffer()?,
        };
        let (source_width, source_height) = (buffer.width() as usize, buffer.height() as usize);
        let pixels = buffer.as_nopadding_buffer(&mut self.padded);
        // 창 크기가 바뀌어도 처음 크기를 지킨다. 남는 곳은 검다.
        self.rgb.clear();
        self.rgb.resize(width * height * 3, 0);
        let columns = width.min(source_width);
        for y in 0..height.min(source_height) {
            let from = &pixels[y * source_width * 4..(y * source_width + columns) * 4];
            let to = &mut self.rgb[y * width * 3..(y * width + columns) * 3];
            for (to, from) in to.chunks_exact_mut(3).zip(from.chunks_exact(4)) {
                to.copy_from_slice(&[from[2], from[1], from[0]]);
            }
        }
        let mut latest = self.sink.latest.lock().expect("latest");
        latest.serial += 1;
        latest.time_us = time_us;
        std::mem::swap(&mut latest.rgb, &mut self.rgb);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<()> {
        self.sink.closed.store(true, Ordering::Release);
        Ok(())
    }
}

fn start_capture(
    target: Target,
    fps: u32,
    mut sink: Sink,
) -> Result<CaptureControl<Handler, anyhow::Error>> {
    let cursor = if GraphicsCaptureApi::is_cursor_settings_supported()? {
        CursorCaptureSettings::WithCursor
    } else {
        CursorCaptureSettings::Default
    };
    let border = if GraphicsCaptureApi::is_border_settings_supported()? {
        DrawBorderSettings::WithoutBorder
    } else {
        DrawBorderSettings::Default
    };
    let interval = if GraphicsCaptureApi::is_minimum_update_interval_supported()? {
        MinimumUpdateIntervalSettings::Custom(Duration::from_secs(1) / fps)
    } else {
        MinimumUpdateIntervalSettings::Default
    };
    macro_rules! start {
        ($item:expr) => {
            Handler::start_free_threaded(Settings::new(
                $item,
                cursor,
                border,
                SecondaryWindowSettings::Default,
                interval,
                DirtyRegionSettings::Default,
                ColorFormat::Bgra8,
                sink,
            ))
        };
    }
    let control = match target {
        Target::Region(region) => {
            let monitor = screen::monitor_for(region)?;
            sink.crop = Some(Rect {
                x: region.x - monitor.rect.x,
                y: region.y - monitor.rect.y,
                ..region
            });
            start!(Monitor::from_raw_hmonitor(monitor.handle as *mut _))
        }
        Target::Window(hwnd) => start!(Window::from_raw_hwnd(hwnd as *mut _)),
    };
    control.map_err(|error| anyhow!("화면 받기를 시작하지 못했습니다: {error}"))
}

/// 녹화 시각의 화면을 정한 FPS로 골라 쓴다. 쓰기가 밀리면 그 사이 화면은 건너뛴다.
fn write_frames(
    mut writer: ProjectWriter,
    latest: &Mutex<Latest>,
    clock: &Mutex<RecordingClock>,
    stop_at: &AtomicU64,
    interval: Duration,
) -> Result<(ProjectWriter, u64)> {
    let mut seen = 0;
    let mut rgb = Vec::new();
    let mut next = Instant::now();
    loop {
        let stopped = stop_at.load(Ordering::Acquire);
        let now = if stopped == 0 { now_us() } else { stopped };
        let (position, paused) = {
            let clock = clock.lock().expect("clock");
            (clock.position_us(now), clock.is_paused())
        };
        let fresh = {
            let latest = latest.lock().expect("latest");
            let fresh = latest.serial != seen && !paused;
            if fresh {
                seen = latest.serial;
                rgb.clone_from(&latest.rgb);
            }
            fresh.then_some(latest.time_us)
        };
        if let Some(time_us) = fresh {
            let time = clock.lock().expect("clock").position_us(time_us);
            writer.add_frame(time.min(position), &rgb)?;
        }
        if stopped != 0 {
            return Ok((writer, position));
        }
        next += interval;
        let wait = next.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            next = Instant::now();
        }
        thread::sleep(wait);
    }
}

/// 화면 받기는 시작해도 첫 화면이 늦게 온다(CI 러너에서 1초 안팎). 그 전에 시계를 시작하면
/// 영상 첫머리가 소리보다 늦게 찍힌 그림으로 멈춘다.
fn wait_for_picture(latest: &Mutex<Latest>) {
    let started = Instant::now();
    while latest.lock().expect("latest").serial == 0 && started.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(5));
    }
}

pub struct Recorder {
    clock: Arc<Mutex<RecordingClock>>,
    stop_at: StopAt,
    capture: CaptureControl<Handler, anyhow::Error>,
    writer: JoinHandle<Result<(ProjectWriter, u64)>>,
    audio: Result<Option<Loopback>, String>,
    closed: Arc<AtomicBool>,
}

impl Recorder {
    pub fn start(target: Target, fps: u32, with_audio: bool, dir: &Path) -> Result<Self> {
        let size = match target {
            Target::Region(region) => region,
            Target::Window(hwnd) => screen::window_rect(hwnd).context("창이 없습니다")?,
        };
        let (width, height) = (
            u32::try_from(size.width.max(1))?,
            u32::try_from(size.height.max(1))?,
        );
        let writer = ProjectWriter::create(dir, width, height, fps)?;
        // 첫 화면이 들어올 때까지 시계는 시작하지 않아, 그 전의 소리는 담기지 않는다.
        let clock = Arc::new(Mutex::new(RecordingClock::new(u64::MAX)));
        let stop_at: StopAt = Arc::default();
        let audio = if with_audio {
            Loopback::start(clock.clone(), stop_at.clone())
                .map(Some)
                .map_err(|error| format!("{error:#}"))
        } else {
            Ok(None)
        };
        let latest = Arc::new(Mutex::new(Latest::default()));
        let closed = Arc::new(AtomicBool::new(false));
        let sink = Sink {
            latest: latest.clone(),
            closed: closed.clone(),
            crop: None,
            width,
            height,
        };
        let capture = match start_capture(target, fps, sink) {
            Ok(capture) => capture,
            Err(error) => {
                stop_at.store(now_us(), Ordering::Release);
                return Err(error);
            }
        };
        wait_for_picture(&latest);
        *clock.lock().expect("clock") = RecordingClock::new(now_us());
        let writer = {
            let (clock, stop_at) = (clock.clone(), stop_at.clone());
            let interval = Duration::from_secs(1) / fps;
            thread::spawn(move || write_frames(writer, &latest, &clock, &stop_at, interval))
        };
        Ok(Self {
            clock,
            stop_at,
            capture,
            writer,
            audio,
            closed,
        })
    }

    pub fn pause(&self) {
        self.clock.lock().expect("clock").pause(now_us());
    }

    pub fn resume(&self) {
        self.clock.lock().expect("clock").resume(now_us());
    }

    pub fn is_paused(&self) -> bool {
        self.clock.lock().expect("clock").is_paused()
    }

    /// 일시정지를 뺀 녹화 시간.
    pub fn elapsed(&self) -> Duration {
        Duration::from_micros(self.clock.lock().expect("clock").position_us(now_us()))
    }

    /// 녹화하던 창이 닫혔거나 쓰기가 멈췄으면 더 녹화할 수 없다.
    pub fn is_broken(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.writer.is_finished()
    }

    pub fn stop(self) -> Result<Recorded> {
        self.stop_at.store(now_us(), Ordering::Release);
        let written = self
            .writer
            .join()
            .map_err(|_| anyhow!("프레임 쓰기가 중단됐습니다"));
        // 화면 받기를 닫다 난 오류는 이미 쓴 녹화를 버릴 까닭이 되지 않는다.
        let _ = self.capture.stop();
        let (writer, end_us) = written??;
        let (format, samples, audio) = match self.audio {
            Ok(Some(loopback)) => match loopback.finish() {
                Ok((format, samples)) => (Some(format), samples, AudioStatus::Recorded),
                Err(error) => (
                    None,
                    Vec::new(),
                    AudioStatus::Unavailable(format!("{error:#}")),
                ),
            },
            Ok(None) => (None, Vec::new(), AudioStatus::Off),
            Err(reason) => (None, Vec::new(), AudioStatus::Unavailable(reason)),
        };
        let project = writer.finish(end_us, format.map(|format| (format, samples.as_slice())))?;
        Ok(Recorded { project, audio })
    }
}
