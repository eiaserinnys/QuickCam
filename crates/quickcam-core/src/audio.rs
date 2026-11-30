use crate::clock::RecordingClock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioFormat {
    pub fn frames_at(self, us: u64) -> usize {
        (u128::from(us) * u128::from(self.sample_rate) / 1_000_000) as usize
    }
}

pub struct Packet<'a> {
    pub time_us: u64,
    pub silent: bool,
    pub samples: &'a [i16],
}

/// 녹화 시계 위의 연속 PCM. 패킷이 없던 자리는 0이다.
pub struct AudioTrack {
    format: AudioFormat,
    samples: Vec<i16>,
}

impl AudioTrack {
    pub fn new(format: AudioFormat) -> Self {
        Self {
            format,
            samples: Vec::new(),
        }
    }

    pub fn push(&mut self, clock: &RecordingClock, packet: Packet<'_>) {
        let channels = usize::from(self.format.channels);
        let count = packet.samples.len() / channels;
        let sample_rate = u64::from(self.format.sample_rate);
        let time_of = |frame: usize| packet.time_us + frame as u64 * 1_000_000 / sample_rate;
        let mut begin = 0;
        while begin < count {
            if !clock.is_live_at(time_of(begin)) {
                begin += 1;
                continue;
            }
            let mut end = begin + 1;
            while end < count && clock.is_live_at(time_of(end)) {
                end += 1;
            }
            let target = self.format.frames_at(clock.position_us(time_of(begin)));
            let data = (!packet.silent).then(|| &packet.samples[begin * channels..end * channels]);
            self.place(target, data, end - begin);
            begin = end;
        }
    }

    pub fn finish(mut self, clock: &RecordingClock, end_us: u64) -> Vec<i16> {
        let total = self.format.frames_at(clock.position_us(end_us));
        self.samples
            .resize(total * usize::from(self.format.channels), 0);
        self.samples
    }

    fn place(&mut self, target: usize, data: Option<&[i16]>, count: usize) {
        let channels = usize::from(self.format.channels);
        // 패킷 시각은 몇 밀리초씩 흔들린다. 그만큼은 이어 붙여야 딱딱 끊기는 소리가 나지 않는다.
        let tolerance = self.format.sample_rate as usize / 50;
        let mut written = self.samples.len() / channels;
        if target > written + tolerance {
            self.samples.resize(target * channels, 0);
            written = target;
        }
        let overlap = written.saturating_sub(target);
        let skip = if overlap > tolerance {
            overlap.min(count)
        } else {
            0
        };
        match data {
            Some(data) => self.samples.extend_from_slice(&data[skip * channels..]),
            None => self
                .samples
                .resize(self.samples.len() + (count - skip) * channels, 0),
        }
    }
}
