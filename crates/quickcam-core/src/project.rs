//! 녹화 결과 폴더: `project.json`, `frames/*.qoi`, `audio.pcm`.
//! 편집은 `frames` 목록과 `crop`만 고친다. 프레임 파일과 소리는 그대로 둔다.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::audio::AudioFormat;

pub const FORMAT_VERSION: u32 = 1;
const PROJECT_FILE: &str = "project.json";
const AUDIO_FILE: &str = "audio.pcm";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameEntry {
    pub file: String,
    /// 일시정지를 뺀 녹화 시계에서 이 프레임이 찍힌 때.
    pub time_us: u64,
    /// 녹화 때 이 프레임이 화면에 있던 길이. 이 구간의 소리가 프레임을 따라간다.
    pub span_us: u64,
    /// 저장할 때 보여 줄 길이. 처음에는 `span_us`를 반올림한 값이다.
    pub delay_ms: u32,
}

impl FrameEntry {
    pub fn recorded_delay_ms(span_us: u64) -> u32 {
        u32::try_from((span_us + 500) / 1000)
            .unwrap_or(u32::MAX)
            .max(1)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioMeta {
    pub sample_rate: u32,
    pub channels: u16,
    pub file: String,
}

impl AudioMeta {
    pub fn format(&self) -> AudioFormat {
        AudioFormat {
            sample_rate: self.sample_rate,
            channels: self.channels,
        }
    }
}

/// 원본 화소 좌표의 사각형.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: Vec<FrameEntry>,
    pub audio: Option<AudioMeta>,
    #[serde(default)]
    pub crop: Option<Crop>,
}

impl Project {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(PROJECT_FILE);
        let text = fs::read(&path).with_context(|| format!("{} 읽기", path.display()))?;
        let project: Self = serde_json::from_slice(&text)?;
        ensure!(
            project.version == FORMAT_VERSION,
            "지원하지 않는 프로젝트 판 {}",
            project.version
        );
        Ok(project)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let temporary = dir.join("project.json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temporary, dir.join(PROJECT_FILE))?;
        Ok(())
    }

    /// 저장하고 보여 줄 크기. `width`와 `height`는 프레임 파일의 크기다.
    pub fn output_size(&self) -> (u32, u32) {
        self.crop
            .map_or((self.width, self.height), |crop| (crop.width, crop.height))
    }

    /// `output_size` 크기의 RGB 8비트 화소를 왼쪽 위부터 돌려준다.
    pub fn read_frame(&self, dir: &Path, index: usize) -> Result<Vec<u8>> {
        let entry = self.frames.get(index).context("없는 프레임")?;
        self.read_picture(dir, &entry.file)
    }

    /// 목록에서 지운 프레임의 파일도 읽는다.
    pub fn read_picture(&self, dir: &Path, file: &str) -> Result<Vec<u8>> {
        let bytes = fs::read(frame_path(dir, file))?;
        let (header, pixels) = qoi::decode_to_vec(bytes)?;
        if (header.width, header.height) != (self.width, self.height)
            || header.channels != qoi::Channels::Rgb
        {
            bail!("프레임 {file} 크기가 프로젝트와 다릅니다");
        }
        let Some(crop) = self.crop else {
            return Ok(pixels);
        };
        let row = self.width as usize * 3;
        let (left, length) = (crop.x as usize * 3, crop.width as usize * 3);
        Ok(pixels
            .chunks_exact(row)
            .skip(crop.y as usize)
            .take(crop.height as usize)
            .flat_map(|line| &line[left..left + length])
            .copied()
            .collect())
    }

    pub fn read_audio(&self, dir: &Path) -> Result<Vec<i16>> {
        let Some(audio) = &self.audio else {
            return Ok(Vec::new());
        };
        let bytes = fs::read(dir.join(&audio.file))?;
        Ok(bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect())
    }
}

fn frame_path(dir: &Path, file: &str) -> PathBuf {
    dir.join("frames").join(file)
}

/// 녹화하면서 프레임을 쌓는다. 앞과 같은 프레임은 파일을 쓰지 않아 앞 프레임이 길어진다.
pub struct ProjectWriter {
    dir: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    frames: Vec<(String, u64)>,
    last: Vec<u8>,
}

impl ProjectWriter {
    pub fn create(dir: &Path, width: u32, height: u32, fps: u32) -> Result<Self> {
        fs::create_dir_all(dir.join("frames"))?;
        Ok(Self {
            dir: dir.to_owned(),
            width,
            height,
            fps,
            frames: Vec::new(),
            last: Vec::new(),
        })
    }

    /// 새 파일을 썼으면 `true`.
    pub fn add_frame(&mut self, time_us: u64, rgb: &[u8]) -> Result<bool> {
        if self.last == rgb {
            return Ok(false);
        }
        let time_us = match self.frames.last() {
            Some(&(_, previous)) => time_us.max(previous + 1),
            None => 0,
        };
        let encoded = qoi::encode_to_vec(rgb, self.width, self.height)?;
        let file = format!("{:06}.qoi", self.frames.len() + 1);
        fs::write(frame_path(&self.dir, &file), encoded)?;
        self.frames.push((file, time_us));
        self.last.clear();
        self.last.extend_from_slice(rgb);
        Ok(true)
    }

    pub fn finish(self, end_us: u64, audio: Option<(AudioFormat, &[i16])>) -> Result<Project> {
        ensure!(!self.frames.is_empty(), "녹화된 화면이 없습니다");
        let ends = self
            .frames
            .iter()
            .skip(1)
            .map(|&(_, time)| time)
            .chain([end_us]);
        let frames = self
            .frames
            .iter()
            .zip(ends)
            .map(|((file, time_us), end)| {
                let span_us = end.saturating_sub(*time_us).max(1);
                FrameEntry {
                    file: file.clone(),
                    time_us: *time_us,
                    span_us,
                    delay_ms: FrameEntry::recorded_delay_ms(span_us),
                }
            })
            .collect();
        let audio = match audio {
            Some((format, samples)) => {
                let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
                fs::write(self.dir.join(AUDIO_FILE), bytes)?;
                Some(AudioMeta {
                    sample_rate: format.sample_rate,
                    channels: format.channels,
                    file: AUDIO_FILE.into(),
                })
            }
            None => None,
        };
        let project = Project {
            version: FORMAT_VERSION,
            width: self.width,
            height: self.height,
            fps: self.fps,
            frames,
            audio,
            crop: None,
        };
        project.save(&self.dir)?;
        Ok(project)
    }
}
