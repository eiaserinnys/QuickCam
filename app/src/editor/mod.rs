//! 녹화를 마친 뒤의 프레임 편집기. 녹화 임시 폴더를 갖고, 저장과 버리기만 앱에 넘긴다.

mod keys;
mod pictures;
mod view;

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Context, Id, Ui};
use quickcam_core::edit::EditHistory;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::{Crop, FrameEntry, Project};

use pictures::{Key as PictureKey, Pictures};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditRequest {
    Save,
    Discard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Save,
    Keep,
    DelayApply,
    Crop,
    CropApply,
    CropCancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    One,
    Range,
    Toggle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Previous,
    Next,
    First,
    Last,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Undo,
    Redo,
    Delete,
    DeleteBefore,
    DeleteAfter,
    ApplyDelay,
    StartCrop,
    ApplyCrop,
    CancelCrop,
    ClearCrop,
    Select(usize, Pick),
    Extend(Step),
    SelectAll,
    First,
    Previous,
    Next,
    Last,
    TogglePlay,
    Retry,
    Save,
    Close,
    Keep,
    Discard,
}

/// 자를 사각형을 끌어 고르는 중.
#[derive(Default)]
struct CropDraft {
    /// 끌기 시작한 원본 화소.
    start: Option<(u32, u32)>,
    rect: Option<Crop>,
}

struct Playing {
    since: Instant,
    from_us: u64,
}

pub struct EditSession {
    dir: PathBuf,
    project: Project,
    pub audio_missing: bool,
    history: EditHistory,
    plan: SavePlan,
    selected: BTreeSet<usize>,
    /// Shift 범위의 시작.
    anchor: usize,
    /// 미리보기에 보이는 프레임.
    cursor: usize,
    playing: Option<Playing>,
    crop: Option<CropDraft>,
    delay_text: String,
    /// `delay_text`가 따라간 프레임과 지연.
    delay_shown: Option<(usize, u32)>,
    confirm_discard: bool,
    /// 마지막으로 저장한 상태.
    saved: Option<(Vec<FrameEntry>, Option<Crop>)>,
    focus: Option<Focus>,
    last_focus: Option<Id>,
    /// 대화상자를 닫은 뒤 돌려줄 초점. 대화상자 층이 걷힌 다음 그림에서 준다.
    restore: Option<Id>,
    /// 앞 그림에서 글 입력 칸에 초점이 있었다.
    typing: bool,
    scroll_to_cursor: bool,
    list_offset: f32,
    pictures: Pictures,
}

impl EditSession {
    pub fn new(context: Context, dir: PathBuf, project: Project, audio_missing: bool) -> Self {
        let pictures = Pictures::new(context, dir.clone(), project.clone());
        Self {
            plan: SavePlan::new(&project),
            dir,
            project,
            audio_missing,
            history: EditHistory::default(),
            selected: BTreeSet::from([0]),
            anchor: 0,
            cursor: 0,
            playing: None,
            crop: None,
            delay_text: String::new(),
            delay_shown: None,
            confirm_discard: false,
            saved: None,
            focus: Some(Focus::Save),
            last_focus: None,
            restore: None,
            typing: false,
            scroll_to_cursor: false,
            list_offset: 0.0,
            pictures,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// 시각 검수가 읽는 상태: 고른 프레임, 보이는 프레임, 재생 중, 지연 칸, 목록 위치.
    pub fn selected(&self) -> &BTreeSet<usize> {
        &self.selected
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    pub fn delay_text(&self) -> &str {
        &self.delay_text
    }

    pub fn list_offset(&self) -> f32 {
        self.list_offset
    }

    pub fn crop_draft(&self) -> Option<Option<Crop>> {
        self.crop.as_ref().map(|draft| draft.rect)
    }

    pub fn is_confirming(&self) -> bool {
        self.confirm_discard
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// 시각 검수가 로딩 중 화면을 찍는다.
    pub fn hold_pictures(&self) {
        self.pictures.hold(true);
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some((self.project.frames.clone(), self.project.crop));
    }

    /// 저장 창에서 돌아왔다.
    pub fn resume(&mut self) {
        self.focus = Some(Focus::Save);
    }

    /// 임시 녹화를 지운다.
    pub fn discard(self) {
        drop(self.pictures);
        // 지우지 못해도 임시 폴더에 남을 뿐이다.
        let _ = std::fs::remove_dir_all(self.dir);
    }

    /// 창 닫기와 Esc. 저장한 상태 그대로면 바로 버리고, 아니면 먼저 묻는다.
    pub fn request_close(&mut self) -> Option<EditRequest> {
        if self.confirm_discard {
            return None;
        }
        let unchanged = self.saved.as_ref().is_some_and(|(frames, crop)| {
            (frames, crop) == (&self.project.frames, &self.project.crop)
        });
        if unchanged {
            return Some(EditRequest::Discard);
        }
        self.playing = None;
        self.confirm_discard = true;
        self.focus = Some(Focus::Keep);
        None
    }

    pub fn ui(&mut self, ui: &mut Ui) -> Option<EditRequest> {
        let context = ui.ctx().clone();
        self.pictures.poll(&context);
        self.restore_focus(&context);
        self.tick(&context);
        let mut request = None;
        for command in self.keys(&context) {
            request = self.run(&context, command).or(request);
        }
        self.pictures.want_preview(self.picture_key(self.cursor));
        let clicked = view::show(ui, self);
        if !clicked.is_empty() {
            context.request_repaint();
        }
        for command in clicked {
            request = self.run(&context, command).or(request);
            // egui는 다른 곳을 누르면 초점을 비운다. 갈 곳을 따로 정하지 않은 동작은
            // 「저장」에 둔다. 누른 단추가 꺼질 때도 같다.
            let lost = context.memory(|memory| memory.focused().is_none());
            if command != Command::Keep && self.focus.is_none() && (lost || !self.enabled(command))
            {
                self.focus = Some(Focus::Save);
            }
        }
        self.after_frame(&context);
        request
    }

    fn enabled(&self, command: Command) -> bool {
        let cropping = self.crop.is_some();
        let first = self.selected.first().copied().unwrap_or(0);
        let last = self.selected.last().copied().unwrap_or(0);
        match command {
            Command::Undo => !cropping && self.history.can_undo(),
            Command::Redo => !cropping && self.history.can_redo(),
            Command::Delete => !cropping && self.selected.len() < self.project.frames.len(),
            Command::DeleteBefore => !cropping && first > 0,
            Command::DeleteAfter => !cropping && last + 1 < self.project.frames.len(),
            Command::ApplyCrop => self.crop.as_ref().is_some_and(|draft| draft.rect.is_some()),
            Command::CancelCrop => cropping,
            Command::Retry | Command::Close | Command::Keep | Command::Discard => true,
            _ => !cropping,
        }
    }

    fn run(&mut self, context: &Context, command: Command) -> Option<EditRequest> {
        if !self.enabled(command) {
            return None;
        }
        let end = self.project.frames.len() - 1;
        match command {
            Command::Undo => self.edit(|history, project, _| history.undo(project)),
            Command::Redo => self.edit(|history, project, _| history.redo(project)),
            Command::Delete => self.edit(EditHistory::remove),
            Command::DeleteBefore => self.edit(EditHistory::remove_before),
            Command::DeleteAfter => self.edit(EditHistory::remove_after),
            Command::ApplyDelay => {
                if let Ok(delay) = self.delay_text.trim().parse() {
                    self.edit(|history, project, selected| {
                        history.set_delay(project, selected, delay)
                    });
                }
                self.delay_shown = None;
            }
            Command::StartCrop => {
                self.playing = None;
                self.crop = Some(CropDraft::default());
                self.focus = Some(Focus::CropCancel);
            }
            Command::ApplyCrop => {
                let rect = self.crop.take().and_then(|draft| draft.rect);
                self.edit(|history, project, _| history.set_crop(project, rect));
                self.focus = Some(Focus::Crop);
            }
            Command::CancelCrop => {
                self.crop = None;
                self.focus = Some(Focus::Crop);
            }
            Command::ClearCrop => {
                self.edit(|history, project, _| history.set_crop(project, None));
                self.focus = Some(Focus::Crop);
            }
            Command::Select(index, pick) => self.select(index, pick),
            Command::Extend(step) => {
                let index = match step {
                    Step::Previous => self.cursor.saturating_sub(1),
                    Step::Next => (self.cursor + 1).min(end),
                    Step::First => 0,
                    Step::Last => end,
                };
                self.select(index, Pick::Range);
                self.scroll_to_cursor = true;
            }
            Command::SelectAll => {
                self.playing = None;
                self.selected = (0..=end).collect();
            }
            Command::First => self.go(0),
            Command::Previous => self.go(self.cursor.saturating_sub(1)),
            Command::Next => self.go((self.cursor + 1).min(end)),
            Command::Last => self.go(end),
            Command::TogglePlay => {
                if self.playing.take().is_none() {
                    if self.cursor == end {
                        self.go(0);
                    }
                    self.playing = Some(Playing {
                        since: Instant::now(),
                        from_us: self.plan.frames[self.cursor].start_us,
                    });
                }
                context.request_repaint();
            }
            Command::Retry => self.pictures.retry(),
            Command::Save => {
                self.playing = None;
                return Some(EditRequest::Save);
            }
            Command::Close => return self.request_close(),
            Command::Keep => {
                self.confirm_discard = false;
                self.restore = self.last_focus;
                context.request_repaint();
            }
            Command::Discard => return Some(EditRequest::Discard),
        }
        None
    }

    /// 편집한 뒤에도 같은 프레임을 고른 채 둔다. 지워졌으면 그 자리의 프레임을 고른다.
    fn edit(
        &mut self,
        change: impl FnOnce(&mut EditHistory, &mut Project, &BTreeSet<usize>) -> bool,
    ) {
        let frames = &self.project.frames;
        let files: HashSet<String> = self
            .selected
            .iter()
            .map(|&index| frames[index].file.clone())
            .collect();
        let current = frames[self.cursor].file.clone();
        let first = self.selected.first().copied().unwrap_or(0);
        if !change(&mut self.history, &mut self.project, &self.selected) {
            return;
        }
        let frames = &self.project.frames;
        self.playing = None;
        self.plan = SavePlan::new(&self.project);
        self.selected = (0..frames.len())
            .filter(|&index| files.contains(&frames[index].file))
            .collect();
        if self.selected.is_empty() {
            self.selected.insert(first.min(frames.len() - 1));
        }
        self.cursor = frames
            .iter()
            .position(|frame| frame.file == current)
            .filter(|index| self.selected.contains(index))
            .unwrap_or_else(|| self.selected.first().copied().unwrap_or(0));
        self.anchor = self.cursor;
        self.delay_shown = None;
        self.scroll_to_cursor = true;
    }

    /// 한 프레임만 고르고 보여 준다.
    fn show_frame(&mut self, index: usize) {
        self.cursor = index;
        self.anchor = index;
        self.selected = BTreeSet::from([index]);
        self.scroll_to_cursor = true;
    }

    fn go(&mut self, index: usize) {
        self.playing = None;
        self.show_frame(index);
    }

    fn select(&mut self, index: usize, pick: Pick) {
        self.playing = None;
        match pick {
            Pick::One => {
                self.show_frame(index);
                // 마우스로 누른 줄은 이미 보인다. 목록을 움직이지 않는다.
                self.scroll_to_cursor = false;
            }
            Pick::Range => {
                self.selected = (self.anchor.min(index)..=self.anchor.max(index)).collect();
                self.cursor = index;
            }
            Pick::Toggle => {
                if !self.selected.remove(&index) {
                    self.selected.insert(index);
                    self.cursor = index;
                } else if self.selected.is_empty() {
                    // 고른 것이 하나는 있어야 한다.
                    self.selected.insert(index);
                } else if self.cursor == index {
                    self.cursor = self.selected.first().copied().unwrap_or(0);
                }
                self.anchor = index;
            }
        }
    }

    /// 편집한 지연대로 지금 시각의 프레임을 고른다.
    fn tick(&mut self, context: &Context) {
        let Some(position) = self.playing.as_ref().map(Playing::position_us) else {
            return;
        };
        let started = self
            .plan
            .frames
            .partition_point(|frame| frame.start_us <= position);
        let index = started.saturating_sub(1);
        if index != self.cursor {
            self.show_frame(index);
        }
        if position >= self.plan.total_us {
            self.playing = None;
            return;
        }
        let frame = self.plan.frames[index];
        let left = frame.start_us + frame.duration_us - position;
        context.request_repaint_after(Duration::from_micros(left));
    }

    fn position_us(&self) -> u64 {
        match &self.playing {
            Some(playing) => playing.position_us().min(self.plan.total_us),
            None => self.plan.frames[self.cursor].start_us,
        }
    }

    fn picture_key(&self, index: usize) -> PictureKey {
        PictureKey {
            file: self.project.frames[index].file.clone(),
            crop: self.project.crop,
        }
    }
}

impl Playing {
    fn position_us(&self) -> u64 {
        self.from_us + self.since.elapsed().as_micros() as u64
    }
}
