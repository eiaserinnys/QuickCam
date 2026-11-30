//! 편집된 프레임 목록을 저장할 영상 시각과 소리 구간으로 바꾼다.

use crate::project::{FrameEntry, Project};

#[derive(Clone, Copy, Debug)]
pub struct PlannedFrame {
    pub source: usize,
    pub start_us: u64,
    pub duration_us: u64,
}

#[derive(Clone, Debug)]
pub struct SavePlan {
    pub frames: Vec<PlannedFrame>,
    pub total_us: u64,
}

impl SavePlan {
    pub fn new(project: &Project) -> Self {
        let mut total_us = 0;
        let frames = project
            .frames
            .iter()
            .enumerate()
            .map(|(source, entry)| {
                // 지연을 고치지 않은 프레임은 녹화 길이를 그대로 써야 소리가 끊기지 않는다.
                let duration_us = if entry.delay_ms == FrameEntry::recorded_delay_ms(entry.span_us)
                {
                    entry.span_us
                } else {
                    u64::from(entry.delay_ms) * 1000
                };
                let start_us = total_us;
                total_us += duration_us;
                PlannedFrame {
                    source,
                    start_us,
                    duration_us,
                }
            })
            .collect();
        Self { frames, total_us }
    }

    /// `index`번째 출력 프레임 동안 낼 PCM. 녹화 구간보다 길면 남는 만큼 0이다.
    pub fn frame_audio(&self, project: &Project, index: usize, source: &[i16]) -> Vec<i16> {
        let Some(audio) = &project.audio else {
            return Vec::new();
        };
        let format = audio.format();
        let channels = usize::from(format.channels);
        let planned = self.frames[index];
        let entry = &project.frames[planned.source];
        let length = format.frames_at(planned.start_us + planned.duration_us)
            - format.frames_at(planned.start_us);
        let from = format.frames_at(entry.time_us);
        let recorded = format.frames_at(entry.time_us + entry.span_us) - from;
        let copy = length
            .min(recorded)
            .min((source.len() / channels).saturating_sub(from));
        let mut out = vec![0; length * channels];
        if copy > 0 {
            out[..copy * channels]
                .copy_from_slice(&source[from * channels..(from + copy) * channels]);
        }
        out
    }
}
