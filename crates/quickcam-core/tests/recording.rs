use std::fs;

use quickcam_core::Quality;
use quickcam_core::audio::{AudioFormat, AudioTrack, Packet};
use quickcam_core::clock::RecordingClock;
use quickcam_core::gif_export::save_gif;
use quickcam_core::plan::SavePlan;
use quickcam_core::project::{AudioMeta, FrameEntry, Project, ProjectWriter};

const RATE: u32 = 48_000;
const STEREO: AudioFormat = AudioFormat {
    sample_rate: RATE,
    channels: 2,
};
const PACKET_US: u64 = 10_000;
const PACKET_FRAMES: usize = 480;

fn frames_at(us: u64) -> usize {
    (us * u64::from(RATE) / 1_000_000) as usize
}

#[test]
fn silence_fills_gaps_and_paused_packets_are_dropped() {
    let start = 5_000_000u64;
    let pause_at = start + 1_500_000;
    let resume_at = start + 2_500_000;
    let stop_at = start + 3_000_000;
    let mut clock = RecordingClock::new(start);
    let mut track = AudioTrack::new(STEREO);
    let loud = vec![1000i16; PACKET_FRAMES * 2];
    let paused_sound = vec![-1000i16; PACKET_FRAMES * 2];

    let mut at = start;
    while at < stop_at {
        if at == pause_at {
            clock.pause(at);
        }
        if at == resume_at {
            clock.resume(at);
        }
        let in_gap = (start + 500_000..start + 1_000_000).contains(&at);
        let paused = (pause_at..resume_at).contains(&at);
        if !in_gap {
            track.push(
                &clock,
                Packet {
                    time_us: at,
                    silent: at == start + 1_200_000,
                    samples: if paused { &paused_sound } else { &loud },
                },
            );
        }
        at += PACKET_US;
    }

    let samples = track.finish(&clock, stop_at);
    let recorded_us = 2_000_000;
    assert!((samples.len() / 2).abs_diff(frames_at(recorded_us)) <= 1);
    let value = |us: u64| samples[frames_at(us) * 2];
    assert_eq!(value(250_000), 1000);
    assert!(
        samples[frames_at(500_000) * 2..frames_at(1_000_000) * 2]
            .iter()
            .all(|&s| s == 0)
    );
    assert!(
        samples[frames_at(1_200_000) * 2..frames_at(1_210_000) * 2]
            .iter()
            .all(|&s| s == 0)
    );
    assert_eq!(value(1_250_000), 1000);
    assert_eq!(value(1_750_000), 1000);
    assert!(samples.iter().all(|&s| s != -1000));
}

#[test]
fn save_plan_keeps_audio_and_video_the_same_length() {
    let span = 100_000u64;
    let mut frames: Vec<FrameEntry> = (0..10)
        .map(|i| FrameEntry {
            file: format!("{i}.qoi"),
            time_us: i * span,
            span_us: span,
            delay_ms: 100,
        })
        .collect();
    let source: Vec<i16> = (0..10)
        .flat_map(|i| vec![i + 1; frames_at(span) * 2])
        .collect();
    for removed in [7, 4, 1] {
        frames.remove(removed);
    }
    frames[2].delay_ms = 200;
    let project = Project {
        version: 1,
        width: 4,
        height: 4,
        fps: 10,
        frames,
        audio: Some(AudioMeta {
            sample_rate: RATE,
            channels: 2,
            file: "audio.pcm".into(),
        }),
        crop: None,
    };

    let plan = SavePlan::new(&project);
    let audio: Vec<i16> = (0..plan.frames.len())
        .flat_map(|i| plan.frame_audio(&project, i, &source))
        .collect();

    assert_eq!(plan.total_us, 800_000);
    assert!((audio.len() / 2).abs_diff(frames_at(plan.total_us)) <= 1);
    for removed_value in [2, 5, 8] {
        assert!(!audio.contains(&removed_value));
    }
    let stretched = plan.frames[2];
    let begin = frames_at(stretched.start_us) * 2;
    let original_end = begin + frames_at(span) * 2;
    let end = begin + frames_at(stretched.duration_us) * 2;
    assert!(audio[begin..original_end].iter().all(|&s| s == 4));
    assert!(audio[original_end..end].iter().all(|&s| s == 0));
    assert_eq!(audio[end], 6);
}

#[test]
fn gif_keeps_frames_delays_and_colors() {
    let dir = tempfile::tempdir().unwrap();
    let (width, height) = (32u32, 24u32);
    let colors: [[u8; 3]; 4] = [[220, 30, 40], [30, 180, 60], [20, 60, 210], [240, 220, 20]];
    let delays_us = [33_000u64, 33_000, 34_000, 100_000];
    let mut writer = ProjectWriter::create(dir.path(), width, height, 30).unwrap();
    let mut time = 0;
    for (color, delay) in colors.iter().zip(delays_us) {
        let rgb = color.repeat((width * height) as usize);
        writer.add_frame(time, &rgb).unwrap();
        time += delay;
    }
    let project = writer.finish(time, None).unwrap();
    let out = dir.path().join("out.gif");
    save_gif(dir.path(), &project, Quality::High, &out, &mut |_, _| {}).unwrap();

    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(fs::File::open(&out).unwrap()).unwrap();
    assert_eq!(
        (u32::from(decoder.width()), u32::from(decoder.height())),
        (width, height)
    );
    let mut canvas = vec![0u8; (width * height * 4) as usize];
    let mut total_cs = 0u32;
    let mut count = 0;
    while let Some(frame) = decoder.read_next_frame().unwrap() {
        total_cs += u32::from(frame.delay);
        for y in 0..usize::from(frame.height) {
            for x in 0..usize::from(frame.width) {
                let from = (y * usize::from(frame.width) + x) * 4;
                if frame.buffer[from + 3] == 0 {
                    continue;
                }
                let to =
                    ((y + usize::from(frame.top)) * width as usize + x + usize::from(frame.left))
                        * 4;
                canvas[to..to + 4].copy_from_slice(&frame.buffer[from..from + 4]);
            }
        }
        let center = ((height / 2 * width + width / 2) * 4) as usize;
        for channel in 0..3 {
            assert!(canvas[center + channel].abs_diff(colors[count][channel]) <= 12);
        }
        count += 1;
    }
    assert_eq!(count, 4);
    assert!((total_cs * 10).abs_diff(200) <= 10);
}

#[test]
fn project_round_trip_does_not_rewrite_unchanged_frames() {
    let dir = tempfile::tempdir().unwrap();
    let first = vec![10u8; 6 * 4 * 3];
    let mut second = first.clone();
    second[0] = 200;
    let sound: Vec<i16> = (0..4800).map(|i| (i % 321) as i16 - 160).collect();

    let mut writer = ProjectWriter::create(dir.path(), 6, 4, 10).unwrap();
    assert!(writer.add_frame(0, &first).unwrap());
    assert!(!writer.add_frame(100_000, &first).unwrap());
    assert!(writer.add_frame(200_000, &second).unwrap());
    writer
        .finish(300_000, Some((STEREO, sound.as_slice())))
        .unwrap();

    let project = Project::load(dir.path()).unwrap();
    assert_eq!((project.width, project.height, project.fps), (6, 4, 10));
    assert_eq!(
        project
            .frames
            .iter()
            .map(|f| f.delay_ms)
            .collect::<Vec<_>>(),
        [200, 100]
    );
    assert_eq!(project.read_frame(dir.path(), 0).unwrap(), first);
    assert_eq!(project.read_frame(dir.path(), 1).unwrap(), second);
    assert_eq!(project.read_audio(dir.path()).unwrap(), sound);
    assert_eq!(fs::read_dir(dir.path().join("frames")).unwrap().count(), 2);
}
