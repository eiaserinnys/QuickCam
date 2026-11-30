//! 주 모니터 전체를 매 프레임 바뀌는 내용으로 덮고 녹화한 뒤, mp4 「높음」 저장 중의
//! 작업 집합과 커밋 크기를 표본으로 잰다.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use quickcam_core::Quality;
use quickcam_core::inspect;
use quickcam_core::plan::SavePlan;
use quickcam_win::testbed::{Memory, process_memory};
use quickcam_win::{Recorder, Target, mp4, screen};
use serde_json::{Value, json};

use super::{Report, Testbed, rect_json};

const FPS: u32 = 30;

struct Sampler {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Memory>,
}

impl Sampler {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || {
            let mut peak = Memory::default();
            loop {
                let last = flag.load(Ordering::Acquire);
                let now = process_memory();
                peak.working_set = peak.working_set.max(now.working_set);
                peak.private = peak.private.max(now.private);
                if last {
                    return peak;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        Self { stop, thread }
    }

    fn peak(self) -> Result<Memory> {
        self.stop.store(true, Ordering::Release);
        self.thread
            .join()
            .map_err(|_| anyhow!("메모리 표본이 중단됐습니다"))
    }
}

fn memory_json(memory: Memory) -> Value {
    json!({
        "working_set_mb": memory.working_set / (1 << 20),
        "private_mb": memory.private / (1 << 20),
    })
}

fn folder_bytes(folder: &Path) -> Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        total += if entry.file_type()?.is_dir() {
            folder_bytes(&entry.path())?
        } else {
            entry.metadata()?.len()
        };
    }
    Ok(total)
}

pub fn run(folder: &Path, seconds: u64, report: &mut Report) -> Result<()> {
    let monitor = screen::primary_monitor()?;
    report.insert("region".into(), rect_json(monitor.rect));
    report.insert("seconds".into(), json!(seconds));
    let pattern = Testbed::spawn("pattern", monitor.rect, &[])?;
    thread::sleep(Duration::from_secs(3));

    let work = folder.join(format!("memory-{seconds}-project"));
    let sampler = Sampler::start();
    let recorder = Recorder::start(Target::Region(monitor.rect), FPS, true, &work)?;
    thread::sleep(Duration::from_secs(seconds));
    let recorded = recorder.stop()?;
    report.insert("recording_peak".into(), memory_json(sampler.peak()?));
    drop(pattern);
    let project = recorded.project;
    report.insert("size".into(), json!([project.width, project.height]));
    report.insert("frames".into(), json!(project.frames.len()));
    report.insert(
        "recorded_ms".into(),
        json!(SavePlan::new(&project).total_us / 1000),
    );
    report.insert("audio".into(), json!(format!("{:?}", recorded.audio)));
    report.insert("project_mb".into(), json!(folder_bytes(&work)? / (1 << 20)));

    thread::sleep(Duration::from_secs(2));
    report.insert("before_save".into(), memory_json(process_memory()));
    let path = folder.join(format!("memory-{seconds}.mp4"));
    let sampler = Sampler::start();
    let started = Instant::now();
    let saved = mp4::save_mp4(&work, &project, Quality::High, &path, &mut |_, _| {});
    report.insert(
        "save_ms".into(),
        json!(started.elapsed().as_millis() as u64),
    );
    report.insert("save_peak".into(), memory_json(sampler.peak()?));
    saved?;
    let info = inspect::mp4(&path)?;
    report.insert(
        "mp4".into(),
        json!({
            "bytes": fs::metadata(&path)?.len(),
            "duration_ms": info.duration_ms,
            "video_ms": info.video_ms,
            "audio_ms": info.audio_ms,
        }),
    );
    // 러너 디스크와 산출물 크기를 아낀다.
    fs::remove_dir_all(work)?;
    fs::remove_file(path)?;
    Ok(())
}
