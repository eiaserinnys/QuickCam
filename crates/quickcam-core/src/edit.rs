//! 프레임 목록과 자를 영역을 고치고, 되돌리기와 다시 하기를 둔다.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use crate::project::{Crop, FrameEntry, Project};

pub const HISTORY_LIMIT: usize = 100;
pub const DELAY_RANGE_MS: RangeInclusive<u32> = 10..=60_000;
pub const MIN_CROP: u32 = 16;

impl Crop {
    /// 최소 크기를 지키고 원본 안으로 맞춘다.
    pub fn fitted(self, width: u32, height: u32) -> Self {
        let wide = self.width.max(MIN_CROP).min(width);
        let high = self.height.max(MIN_CROP).min(height);
        Self {
            x: self.x.min(width - wide),
            y: self.y.min(height - high),
            width: wide,
            height: high,
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    frames: Vec<FrameEntry>,
    crop: Option<Crop>,
}

impl Snapshot {
    fn of(project: &Project) -> Self {
        Self {
            frames: project.frames.clone(),
            crop: project.crop,
        }
    }

    /// 프로젝트를 이 상태로 바꾸고 바꾸기 전 상태를 돌려준다.
    fn swap(self, project: &mut Project) -> Self {
        Self {
            frames: std::mem::replace(&mut project.frames, self.frames),
            crop: std::mem::replace(&mut project.crop, self.crop),
        }
    }
}

/// 편집 동작은 모두 바뀐 것이 있으면 `true`를 돌려주고 이력에 남긴다.
#[derive(Default)]
pub struct EditHistory {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl EditHistory {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, project: &mut Project) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(snapshot.swap(project));
        true
    }

    pub fn redo(&mut self, project: &mut Project) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(snapshot.swap(project));
        true
    }

    /// 고른 프레임을 지운다. 한 장도 남지 않는 선택은 지우지 않는다.
    pub fn remove(&mut self, project: &mut Project, selected: &BTreeSet<usize>) -> bool {
        let frames: Vec<FrameEntry> = project
            .frames
            .iter()
            .enumerate()
            .filter(|(index, _)| !selected.contains(index))
            .map(|(_, frame)| frame.clone())
            .collect();
        self.replace_frames(project, frames)
    }

    /// 고른 첫 프레임 앞을 모두 지운다.
    pub fn remove_before(&mut self, project: &mut Project, selected: &BTreeSet<usize>) -> bool {
        let Some(&first) = selected.first() else {
            return false;
        };
        let frames = project.frames.get(first..).unwrap_or_default().to_vec();
        self.replace_frames(project, frames)
    }

    /// 고른 마지막 프레임 뒤를 모두 지운다.
    pub fn remove_after(&mut self, project: &mut Project, selected: &BTreeSet<usize>) -> bool {
        let Some(&last) = selected.last() else {
            return false;
        };
        let frames = project.frames.get(..=last).unwrap_or_default().to_vec();
        self.replace_frames(project, frames)
    }

    pub fn set_delay(
        &mut self,
        project: &mut Project,
        selected: &BTreeSet<usize>,
        delay_ms: u32,
    ) -> bool {
        let delay_ms = delay_ms.clamp(*DELAY_RANGE_MS.start(), *DELAY_RANGE_MS.end());
        let mut frames = project.frames.clone();
        for &index in selected {
            if let Some(frame) = frames.get_mut(index) {
                frame.delay_ms = delay_ms;
            }
        }
        self.replace_frames(project, frames)
    }

    /// `None`이나 원본 전체는 자르기 해제다.
    pub fn set_crop(&mut self, project: &mut Project, crop: Option<Crop>) -> bool {
        let (width, height) = (project.width, project.height);
        let crop = crop
            .map(|crop| crop.fitted(width, height))
            .filter(|crop| (crop.width, crop.height) != (width, height));
        if crop == project.crop {
            return false;
        }
        self.remember(project);
        project.crop = crop;
        true
    }

    fn replace_frames(&mut self, project: &mut Project, frames: Vec<FrameEntry>) -> bool {
        if frames.is_empty() || frames == project.frames {
            return false;
        }
        self.remember(project);
        project.frames = frames;
        true
    }

    fn remember(&mut self, project: &Project) {
        if self.undo.len() == HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(Snapshot::of(project));
        self.redo.clear();
    }
}
