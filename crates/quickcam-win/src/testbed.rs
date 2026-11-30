//! CI 측정(`--measure`)이 쓰는 시험 창, 시험음, 메모리 표본. 녹화와 저장 경로는 여기서 쓰지 않는다.

use std::cell::RefCell;
use std::ffi::c_void;
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat, initialize_mta};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DIB_RGB_COLORS,
    DeleteObject, EndPaint, FillRect, HDC, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject,
    UpdateWindow,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetWindowRect, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SetForegroundWindow, TranslateMessage, WM_PAINT, WNDCLASSW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, w};

pub use crate::recorder::now_us;
use crate::screen::{self, Rect};

/// 표식 창이 녹화할 곳보다 사방으로 큰 만큼.
pub const MARKER_MARGIN: i32 = 40;
/// 녹화할 곳의 왼쪽 위와 오른쪽 아래에 그리는 표식 한 변.
pub const MARKER_SIDE: i32 = 40;
pub const MARKER_BACKGROUND: [u8; 3] = [90, 90, 90];
pub const MARKER_TOP_LEFT: [u8; 3] = [220, 20, 20];
pub const MARKER_BOTTOM_RIGHT: [u8; 3] = [20, 40, 220];

const TONE_RATE: u32 = 48_000;
const BLOCK: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct Tone {
    /// 소리가 나고 화면이 번쩍이기 시작할 때(QPC 마이크로초).
    pub at_us: u64,
    pub frequency: f32,
}

enum Paint {
    Markers,
    Flash(bool),
    Pattern { source: HDC, offset: i32 },
}

thread_local! {
    static PAINT: RefCell<Paint> = const { RefCell::new(Paint::Markers) };
}

fn color([r, g, b]: [u8; 3]) -> COLORREF {
    COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16)
}

fn fill(context: HDC, left: i32, top: i32, width: i32, height: i32, rgb: [u8; 3]) {
    let area = RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    unsafe {
        let brush = CreateSolidBrush(color(rgb));
        FillRect(context, &area, brush);
        let _ = DeleteObject(brush.into());
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_PAINT {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    let mut paint = PAINTSTRUCT::default();
    let context = unsafe { BeginPaint(hwnd, &mut paint) };
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    PAINT.with_borrow(|state| match state {
        Paint::Markers => {
            fill(context, 0, 0, width, height, MARKER_BACKGROUND);
            fill(
                context,
                MARKER_MARGIN,
                MARKER_MARGIN,
                MARKER_SIDE,
                MARKER_SIDE,
                MARKER_TOP_LEFT,
            );
            fill(
                context,
                width - MARKER_MARGIN - MARKER_SIDE,
                height - MARKER_MARGIN - MARKER_SIDE,
                MARKER_SIDE,
                MARKER_SIDE,
                MARKER_BOTTOM_RIGHT,
            );
        }
        Paint::Flash(on) => {
            let value = if *on { 255 } else { 0 };
            fill(context, 0, 0, width, height, [value; 3]);
        }
        Paint::Pattern { source, offset } => {
            let _ = unsafe {
                BitBlt(
                    context,
                    0,
                    0,
                    width,
                    height,
                    Some(*source),
                    0,
                    *offset,
                    SRCCOPY,
                )
            };
        }
    });
    let _ = unsafe { EndPaint(hwnd, &paint) };
    LRESULT(0)
}

fn create(area: Rect, title: &str) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: w!("QuickCamTestbed"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("QuickCamTestbed"),
            &HSTRING::from(title),
            WS_POPUP | WS_VISIBLE,
            area.x,
            area.y,
            area.width,
            area.height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = SetForegroundWindow(hwnd);
        // 다른 배율의 모니터에 만들어도 물리 화소 크기를 지킨다.
        screen::place_window(hwnd.0 as isize, area);
        Ok(hwnd)
    }
}

fn pump() {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        let _ = unsafe { TranslateMessage(&message) };
        unsafe { DispatchMessageW(&message) };
    }
}

fn repaint(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
    let _ = unsafe { UpdateWindow(hwnd) };
}

/// 표식 창을 띄운다. 부른 쪽이 이 프로세스를 끝낼 때까지 돌아오지 않는다.
pub fn show_markers(area: Rect, title: &str) -> Result<()> {
    PAINT.set(Paint::Markers);
    create(area, title)?;
    loop {
        pump();
        thread::sleep(Duration::from_millis(15));
    }
}

/// 매번 다른 그림이 되도록 색 덩어리를 위로 밀어 올린다. 돌아오지 않는다.
pub fn show_pattern(area: Rect) -> Result<()> {
    let (width, height) = (area.width as usize, area.height as usize);
    let source = unsafe {
        let context = CreateCompatibleDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            None,
            &screen::dib_info(area.width, area.height * 2),
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )?;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width * height * 2);
        let mut seed = 0x2545_f491_u32;
        let mut colors = vec![0_u32; width.div_ceil(BLOCK)];
        // 아래 절반은 위 절반과 같아야 이어서 돈다.
        for y in 0..height {
            if y % BLOCK == 0 {
                for value in &mut colors {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    *value = seed & 0x00ff_ffff;
                }
            }
            for x in 0..width {
                // 덩어리 안에도 무늬를 둬 인코더가 평평한 그림만 받지 않게 한다.
                let checker = if (x / 4 + y / 4) % 2 == 0 {
                    0x0018_1818
                } else {
                    0
                };
                let value = colors[x / BLOCK] ^ checker;
                pixels[y * width + x] = value;
                pixels[(y + height) * width + x] = value;
            }
        }
        SelectObject(context, bitmap.into());
        context
    };
    PAINT.set(Paint::Pattern { source, offset: 0 });
    let hwnd = create(area, "QuickCam testbed pattern")?;
    let mut offset = 0;
    loop {
        pump();
        offset = (offset + 6) % area.height;
        PAINT.set(Paint::Pattern { source, offset });
        repaint(hwnd);
        if unsafe { DwmFlush() }.is_err() {
            thread::sleep(Duration::from_millis(16));
        }
    }
}

/// 시험음을 실제로 어떻게 냈는지. 녹음이 조용하면 어느 쪽 문제인지 가른다.
#[derive(Clone, Debug, Default)]
pub struct Played {
    pub device: String,
    pub volume: f32,
    pub muted: bool,
    /// 장치에 쓴 소리 표본 가운데 0이 아닌 것의 수.
    pub loud_frames: u64,
}

/// 검은 창을 띄우고, `tones`마다 흰색으로 번쩍이면서 같은 때에 소리를 낸다.
/// 번쩍임을 그린 때(QPC 마이크로초)와 소리를 낸 내용을 돌려준다.
pub fn show_flashes(area: Rect, tones: &[Tone], length_us: u64) -> Result<(Vec<u64>, Played)> {
    PAINT.set(Paint::Flash(false));
    let hwnd = create(area, "QuickCam testbed flash")?;
    let schedule = tones.to_vec();
    let sound = thread::spawn(move || play(&schedule, length_us));
    let mut painted = Vec::new();
    for tone in tones {
        // 그린 것이 화면에 나가기까지 반 프레임쯤 걸린다.
        wait_until(tone.at_us.saturating_sub(8_000));
        PAINT.set(Paint::Flash(true));
        repaint(hwnd);
        let _ = unsafe { DwmFlush() };
        painted.push(now_us());
        wait_until(tone.at_us + length_us);
        PAINT.set(Paint::Flash(false));
        repaint(hwnd);
    }
    let played = sound
        .join()
        .map_err(|_| anyhow::anyhow!("시험음 재생이 중단됐습니다"))??;
    Ok((painted, played))
}

fn wait_until(at_us: u64) {
    while now_us() < at_us {
        pump();
        thread::sleep(Duration::from_millis(1));
    }
}

/// 기본 출력 장치로 낸다. 장치 시계로 계산해 각 소리의 첫 표본이 `at_us`에 나가게 한다.
fn play(tones: &[Tone], length_us: u64) -> Result<Played> {
    initialize_mta().ok()?;
    let device = DeviceEnumerator::new()?
        .get_default_device(Direction::Render)
        .context("소리 출력 장치가 없습니다")?;
    let endpoint: IAudioEndpointVolume =
        unsafe { device.as_immdevice().Activate(CLSCTX_ALL, None)? };
    let mut played_log = Played {
        device: device.get_friendlyname()?,
        volume: unsafe { endpoint.GetMasterVolumeLevelScalar()? },
        muted: unsafe { endpoint.GetMute()? }.as_bool(),
        loud_frames: 0,
    };
    let mut client = device.get_iaudioclient()?;
    let wave = WaveFormat::new(16, 16, SampleType::Int, TONE_RATE as usize, 2, None);
    client.initialize_client(
        &wave,
        Direction::Render,
        StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: 1_000_000,
        },
        None,
    )?;
    let render = client.get_audiorenderclient()?;
    let clock = client.get_audioclock()?;
    let frequency = clock.get_frequency()?.max(1);
    let size = client.get_buffer_size()?;
    let end_us = tones.last().map_or(0, |tone| tone.at_us) + length_us + 500_000;
    let mut written = 0_u64;
    client.start_stream()?;
    while now_us() < end_us {
        let free = size - client.get_current_padding()?;
        if free > 0 {
            let (position, at_100ns) = clock.get_position()?;
            let played = position as f64 / frequency as f64 * f64::from(TONE_RATE);
            let mut bytes = Vec::with_capacity(free as usize * 4);
            for index in 0..u64::from(free) {
                let ahead = (written + index) as f64 - played;
                let time = at_100ns as f64 / 10.0 + ahead * 1e6 / f64::from(TONE_RATE);
                let value = tones
                    .iter()
                    .find(|tone| {
                        time >= tone.at_us as f64 && time < (tone.at_us + length_us) as f64
                    })
                    .map_or(0.0, |tone| {
                        let seconds = (time - tone.at_us as f64) / 1e6;
                        (seconds * f64::from(tone.frequency) * std::f64::consts::TAU).sin()
                            * 16_000.0
                    });
                played_log.loud_frames += u64::from(value as i16 != 0);
                let sample = (value as i16).to_le_bytes();
                bytes.extend_from_slice(&sample);
                bytes.extend_from_slice(&sample);
            }
            render.write_to_device(&bytes, None)?;
            written += u64::from(free);
        }
        thread::sleep(Duration::from_millis(5));
    }
    client.stop_stream()?;
    Ok(played_log)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    pub working_set: u64,
    /// 커밋 크기(private bytes).
    pub private: u64,
}

pub fn process_memory() -> Memory {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // 자기 프로세스를 묻는 것이라 실패하지 않는다. 실패하면 0으로 남는다.
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    Memory {
        working_set: counters.WorkingSetSize as u64,
        private: counters.PrivateUsage as u64,
    }
}

/// 보이지 않는 테두리까지 든 창 사각형(`GetWindowRect`).
pub fn outer_rect(hwnd: isize) -> Option<Rect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(screen::handle(hwnd), &mut rect) }.ok()?;
    Some(Rect::from_win32(rect))
}

/// 임시: 기본 출력의 루프백과 모든 녹음 장치가 시험음을 받는지 본다.
pub fn probe_loopback() -> Result<String> {
    use wasapi::DeviceCollection;
    initialize_mta().ok()?;
    let mut text = String::new();
    let enumerator = DeviceEnumerator::new()?;
    let mut sources: Vec<(String, wasapi::Device)> = vec![(
        "loopback default".into(),
        enumerator.get_default_device(Direction::Render)?,
    )];
    for direction in [Direction::Render, Direction::Capture] {
        let list: DeviceCollection = enumerator.get_device_collection(direction)?;
        for index in 0..list.get_nbr_devices()? {
            let device = list.get_device_at_index(index)?;
            sources.push((
                format!("{direction:?} {}", device.get_friendlyname()?),
                device,
            ));
        }
    }
    for (name, device) in sources {
        let result: Result<String> = (|| {
            let mut client = device.get_iaudioclient()?;
            let mix = client.get_mixformat()?;
            let wave = WaveFormat::new(16, 16, SampleType::Int, 48_000, 2, None);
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
            let meter: windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation = unsafe {
                DeviceEnumerator::new()?
                    .get_default_device(Direction::Render)?
                    .as_immdevice()
                    .Activate(CLSCTX_ALL, None)?
            };
            let mut meter_peak = 0.0_f32;
            let first = now_us() + 500_000;
            let tones = [
                Tone {
                    at_us: first,
                    frequency: 800.0,
                },
                Tone {
                    at_us: first + 500_000,
                    frequency: 1000.0,
                },
            ];
            let sound = thread::spawn(move || play(&tones, 100_000));
            let (mut peak, mut packets, mut silent, mut frames) = (0u16, 0u32, 0u32, 0u64);
            let mut stamps = Vec::new();
            while now_us() < first + 1_200_000 {
                meter_peak = meter_peak.max(unsafe { meter.GetPeakValue() }?);
                while let Some(count) = reader.get_next_packet_size()?.filter(|&c| c > 0) {
                    let mut bytes = vec![0u8; count as usize * 4];
                    let (read, info) = reader.read_from_device(&mut bytes)?;
                    packets += 1;
                    silent += u32::from(info.flags.silent);
                    frames += u64::from(read);
                    if stamps.len() < 3 {
                        stamps.push((info.timestamp / 10) as i64 - now_us() as i64);
                    }
                    for pair in bytes.chunks_exact(2) {
                        peak = peak.max(i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs());
                    }
                }
                thread::sleep(Duration::from_millis(10));
            }
            client.stop_stream()?;
            let played = sound.join().map_err(|_| anyhow::anyhow!("play"))??;
            Ok(format!(
                "mix {}Hz {}ch meter={meter_peak} peak={peak} packets={packets} silent={silent} frames={frames} stamp-now={stamps:?} loud_written={}",
                mix.get_samplespersec(),
                mix.get_nchannels(),
                played.loud_frames
            ))
        })();
        text.push_str(&format!(
            "{name}: {}\n",
            result.unwrap_or_else(|e| format!("{e:#}"))
        ));
    }
    Ok(text)
}
