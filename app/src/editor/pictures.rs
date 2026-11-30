//! 뒤 스레드가 프레임을 풀어 미리보기와 썸네일 texture를 채운다.
//! 미리보기는 늘 가장 새로 원하는 프레임을 풀어, 풀기가 밀리면 사이 프레임은 건너뛴다.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use quickcam_core::project::{Crop, Project};

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub file: String,
    pub crop: Option<Crop>,
}

#[derive(Default)]
struct Wanted {
    preview: Option<Key>,
    thumbs: VecDeque<Key>,
    thumb_box: [usize; 2],
    retry: bool,
    /// 시각 검수가 로딩 중 화면을 찍으려고 멈춘다.
    held: bool,
    stop: bool,
}

enum Loaded {
    Preview(Key, Result<ColorImage, String>),
    Thumb(Key, ColorImage),
}

type Shared = Arc<(Mutex<Wanted>, Condvar)>;

pub struct Pictures {
    shared: Shared,
    loaded: Receiver<Loaded>,
    worker: Option<JoinHandle<()>>,
    preview: Option<(Key, Result<TextureHandle, String>)>,
    thumbs: HashMap<Key, TextureHandle>,
}

impl Pictures {
    pub fn new(context: Context, dir: PathBuf, project: Project) -> Self {
        let shared = Shared::default();
        let (send, loaded) = mpsc::channel();
        let wanted = shared.clone();
        let worker = thread::spawn(move || work(&wanted, &send, &dir, project, &context));
        Self {
            shared,
            loaded,
            worker: Some(worker),
            preview: None,
            thumbs: HashMap::new(),
        }
    }

    pub fn poll(&mut self, context: &Context) {
        while let Ok(loaded) = self.loaded.try_recv() {
            match loaded {
                Loaded::Preview(key, picture) => {
                    let texture = picture.map(|image| {
                        context.load_texture("preview-frame", image, TextureOptions::LINEAR)
                    });
                    self.preview = Some((key, texture));
                }
                Loaded::Thumb(key, image) => {
                    let texture = context.load_texture("thumb", image, TextureOptions::LINEAR);
                    self.thumbs.insert(key, texture);
                }
            }
        }
    }

    /// 마지막으로 푼 미리보기와 그 프레임.
    pub fn preview(&self) -> Option<&(Key, Result<TextureHandle, String>)> {
        self.preview.as_ref()
    }

    pub fn thumb(&self, key: &Key) -> Option<&TextureHandle> {
        self.thumbs.get(key)
    }

    pub fn want_preview(&self, key: Key) {
        self.change(|wanted| wanted.preview = Some(key));
    }

    /// 지금 보이는데 아직 없는 썸네일. 앞서 원하던 것은 버린다.
    pub fn want_thumbs(&self, keys: Vec<Key>, size: [usize; 2]) {
        self.change(|wanted| {
            wanted.thumbs = keys.into();
            wanted.thumb_box = size;
        });
    }

    pub fn retry(&mut self) {
        self.preview = None;
        self.change(|wanted| wanted.retry = true);
    }

    pub fn hold(&self, held: bool) {
        self.change(|wanted| wanted.held = held);
    }

    fn change(&self, edit: impl FnOnce(&mut Wanted)) {
        let (lock, ready) = &*self.shared;
        edit(&mut lock.lock().expect("pictures"));
        ready.notify_one();
    }
}

impl Drop for Pictures {
    /// 프레임 파일을 읽는 스레드가 끝난 뒤에야 임시 폴더를 지울 수 있다.
    fn drop(&mut self) {
        self.change(|wanted| wanted.stop = true);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn work(
    shared: &Shared,
    send: &Sender<Loaded>,
    dir: &std::path::Path,
    mut project: Project,
    context: &Context,
) {
    let mut shown: Option<Key> = None;
    let mut done: HashSet<Key> = HashSet::new();
    loop {
        let (preview, thumb) = {
            let (lock, ready) = &**shared;
            let mut wanted = lock.lock().expect("pictures");
            loop {
                if wanted.stop {
                    return;
                }
                if std::mem::take(&mut wanted.retry) {
                    shown = None;
                    done.clear();
                }
                if !wanted.held {
                    let preview = wanted.preview.clone();
                    let preview = preview.filter(|key| shown.as_ref() != Some(key));
                    let mut thumb = None;
                    while thumb.is_none()
                        && let Some(key) = wanted.thumbs.pop_front()
                    {
                        if !done.contains(&key) {
                            thumb = Some((key, wanted.thumb_box));
                        }
                    }
                    if preview.is_some() || thumb.is_some() {
                        break (preview, thumb);
                    }
                }
                wanted = ready.wait(wanted).expect("pictures");
            }
        };
        let mut decode = |key: &Key| -> anyhow::Result<(Vec<u8>, [usize; 2])> {
            project.crop = key.crop;
            let (width, height) = project.output_size();
            let rgb = project.read_picture(dir, &key.file)?;
            Ok((rgb, [width as usize, height as usize]))
        };
        if let Some(key) = preview {
            let picture = decode(&key)
                .map(|(rgb, size)| ColorImage::from_rgb(size, &rgb))
                .map_err(|error| format!("{error:#}"));
            shown = Some(key.clone());
            if send.send(Loaded::Preview(key, picture)).is_err() {
                return;
            }
            context.request_repaint();
        }
        if let Some((key, fit)) = thumb {
            done.insert(key.clone());
            // 풀지 못한 썸네일은 빈 자리로 남고, 미리보기가 까닭을 알린다.
            if let Ok((rgb, size)) = decode(&key) {
                if send
                    .send(Loaded::Thumb(key, shrink(&rgb, size, fit)))
                    .is_err()
                {
                    return;
                }
                context.request_repaint();
            }
        }
    }
}

/// 비율을 지키며 `fit` 안으로 줄인다. 칸마다 원본 화소를 평균한다.
fn shrink(rgb: &[u8], source: [usize; 2], fit: [usize; 2]) -> ColorImage {
    let [width, height] = source;
    let scale = (fit[0] as f32 / width as f32)
        .min(fit[1] as f32 / height as f32)
        .min(1.0);
    let size = [width, height].map(|side| ((side as f32 * scale).round() as usize).max(1));
    let span = |at: usize, from: usize, to: usize| (at * from / to)..((at + 1) * from / to);
    let pixels = (0..size[0] * size[1])
        .map(|index| {
            let columns = span(index % size[0], width, size[0]);
            let rows = span(index / size[0], height, size[1]);
            let count = (columns.len() * rows.len()) as u32;
            let mut sum = [0u32; 3];
            for y in rows {
                for pixel in
                    rgb[(y * width + columns.start) * 3..(y * width + columns.end) * 3].chunks(3)
                {
                    for channel in 0..3 {
                        sum[channel] += u32::from(pixel[channel]);
                    }
                }
            }
            let [r, g, b] = sum.map(|value| (value / count) as u8);
            Color32::from_rgb(r, g, b)
        })
        .collect();
    ColorImage::new(size, pixels)
}
