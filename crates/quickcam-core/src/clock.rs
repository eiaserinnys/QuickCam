#[derive(Clone, Debug)]
pub struct RecordingClock {
    start_us: u64,
    pauses: Vec<(u64, Option<u64>)>,
}

impl RecordingClock {
    pub fn new(start_us: u64) -> Self {
        Self {
            start_us,
            pauses: Vec::new(),
        }
    }

    pub fn pause(&mut self, at_us: u64) {
        if !self.is_paused() {
            self.pauses.push((at_us, None));
        }
    }

    pub fn resume(&mut self, at_us: u64) {
        if let Some((_, end @ None)) = self.pauses.last_mut() {
            *end = Some(at_us);
        }
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.pauses.last(), Some((_, None)))
    }

    pub fn is_live_at(&self, at_us: u64) -> bool {
        at_us >= self.start_us
            && !self
                .pauses
                .iter()
                .any(|&(from, to)| at_us >= from && to.is_none_or(|to| at_us < to))
    }

    pub fn position_us(&self, at_us: u64) -> u64 {
        let paused: u64 = self
            .pauses
            .iter()
            .map(|&(from, to)| to.unwrap_or(at_us).min(at_us).saturating_sub(from))
            .sum();
        at_us.saturating_sub(self.start_us).saturating_sub(paused)
    }
}
