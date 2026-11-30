//! 저장 창 뒤의 일: 예상 크기 계산과 저장은 다른 스레드에서 한다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use quickcam_core::Quality;
use quickcam_core::estimate;
use quickcam_core::gif_export::save_gif;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::Project;
use quickcam_win::{AudioStatus, Recorded};

use crate::bar::clock_text;
use crate::save_view::{Format, SaveFocus, SaveModel, Stage};

struct Job {
    done: Receiver<Result<(), String>>,
    permille: Arc<AtomicU32>,
    path: PathBuf,
}

pub struct SaveSession {
    pub model: SaveModel,
    /// 녹화가 담긴 임시 프로젝트 폴더.
    dir: PathBuf,
    project: Project,
    context: egui::Context,
    estimate: Option<Receiver<(Quality, Option<u64>)>>,
    job: Option<Job>,
    pub saved: Option<PathBuf>,
}

impl SaveSession {
    pub fn new(context: egui::Context, dir: PathBuf, recorded: Recorded) -> Self {
        let Recorded { project, audio } = recorded;
        let length = std::time::Duration::from_micros(SavePlan::new(&project).total_us);
        let preview = project.read_frame(&dir, 0).ok().map(|rgb| {
            let size = [project.width as usize, project.height as usize];
            context.load_texture(
                "preview",
                egui::ColorImage::from_rgb(size, &rgb),
                egui::TextureOptions::LINEAR,
            )
        });
        let model = SaveModel {
            stage: Stage::Ready,
            format: Format::Mp4,
            quality: Quality::High,
            estimate: None,
            summary: format!(
                "{} · {}×{}",
                clock_text(length),
                project.width,
                project.height
            ),
            audio_missing: matches!(audio, AudioStatus::Unavailable(_)),
            preview,
            confirm_discard: false,
            focus: Some(SaveFocus::Save),
        };
        let mut session = Self {
            model,
            dir,
            project,
            context,
            estimate: None,
            job: None,
            saved: None,
        };
        session.refresh_estimate();
        session
    }

    pub fn is_saving(&self) -> bool {
        self.job.is_some()
    }

    /// 형식이나 화질을 바꿨다.
    pub fn choices_changed(&mut self) {
        self.model.stage = Stage::Ready;
        self.refresh_estimate();
    }

    fn refresh_estimate(&mut self) {
        let quality = self.model.quality;
        if self.model.format == Format::Mp4 {
            self.estimate = None;
            self.model.estimate = Some(estimate::mp4_bytes(&self.project, quality));
            return;
        }
        let (send, receive) = mpsc::channel();
        let (dir, project, context) =
            (self.dir.clone(), self.project.clone(), self.context.clone());
        thread::spawn(move || {
            let bytes = estimate::gif_bytes(&dir, &project, quality).ok();
            // 그 사이 선택이 바뀌었으면 받는 쪽이 없다.
            let _ = send.send((quality, bytes));
            context.request_repaint();
        });
        self.model.estimate = None;
        self.estimate = Some(receive);
    }

    pub fn save(&mut self, path: PathBuf) {
        let (send, done) = mpsc::channel();
        let permille = Arc::new(AtomicU32::new(0));
        let (dir, project, context) =
            (self.dir.clone(), self.project.clone(), self.context.clone());
        let (format, quality) = (self.model.format, self.model.quality);
        let (target, progress) = (path.clone(), permille.clone());
        thread::spawn(move || {
            let mut report = |count: usize, total: usize| {
                let value = (count * 1000 / total.max(1)) as u32;
                progress.store(value, Ordering::Relaxed);
                context.request_repaint();
            };
            let result = write(&dir, &project, format, quality, &target, &mut report);
            let _ = send.send(result.map_err(|error| format!("{error:#}")));
            context.request_repaint();
        });
        self.model.stage = Stage::Saving(0.0);
        self.job = Some(Job {
            done,
            permille,
            path,
        });
    }

    pub fn poll(&mut self) {
        if let Some(receive) = &self.estimate
            && let Ok((quality, bytes)) = receive.try_recv()
        {
            if quality == self.model.quality {
                self.model.estimate = bytes;
            }
            self.estimate = None;
        }
        let Some(job) = &self.job else {
            return;
        };
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("저장이 중단됐습니다".into()),
            Err(TryRecvError::Empty) => {
                let permille = job.permille.load(Ordering::Relaxed);
                self.model.stage = Stage::Saving(permille as f32 / 1000.0);
                return;
            }
        };
        match result {
            Ok(()) => {
                let name = job
                    .path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                self.saved = Some(job.path.clone());
                self.model.stage = Stage::Saved(name);
                self.model.focus = Some(SaveFocus::OpenFolder);
            }
            Err(reason) => {
                self.model.stage = Stage::Failed(reason);
                self.model.focus = Some(SaveFocus::Retry);
            }
        }
        self.job = None;
    }

    /// 임시 녹화를 지운다.
    pub fn discard(self) {
        // 지우지 못해도 임시 폴더에 남을 뿐이다.
        let _ = std::fs::remove_dir_all(self.dir);
    }
}

fn write(
    dir: &Path,
    project: &Project,
    format: Format,
    quality: Quality,
    out: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> anyhow::Result<()> {
    match format {
        Format::Mp4 => quickcam_win::mp4::save_mp4(dir, project, quality, out, progress),
        Format::Gif => save_gif(dir, project, quality, out, progress),
    }
}
