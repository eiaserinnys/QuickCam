use std::collections::BTreeSet;
use std::fs;

use quickcam_core::Quality;
use quickcam_core::edit::EditHistory;
use quickcam_core::gif_export::save_gif;
use quickcam_core::project::{Crop, FrameEntry, Project, ProjectWriter};

type State = (Vec<(String, u32)>, Option<Crop>);

fn state(project: &Project) -> State {
    let frames = project
        .frames
        .iter()
        .map(|f| (f.file.clone(), f.delay_ms))
        .collect();
    (frames, project.crop)
}

fn expected(names: &[(u32, u32)], crop: Option<Crop>) -> State {
    let frames = names
        .iter()
        .map(|&(name, delay)| (format!("{name}.qoi"), delay))
        .collect();
    (frames, crop)
}

fn pick(indices: &[usize]) -> BTreeSet<usize> {
    indices.iter().copied().collect()
}

#[test]
fn edits_apply_in_order_and_undo_redo_restores_them() {
    let mut project = Project {
        version: 1,
        width: 100,
        height: 80,
        fps: 10,
        frames: (0..10)
            .map(|i| FrameEntry {
                file: format!("{i}.qoi"),
                time_us: i * 100_000,
                span_us: 100_000,
                delay_ms: 100,
            })
            .collect(),
        audio: None,
        crop: None,
    };
    let initial = state(&project);
    let mut history = EditHistory::default();
    assert!(!history.can_undo() && !history.can_redo());

    assert!(history.remove(&mut project, &pick(&[2, 5])));
    let all = [0, 1, 3, 4, 6, 7, 8, 9].map(|i| (i, 100));
    assert_eq!(state(&project), expected(&all, None));

    assert!(history.remove_before(&mut project, &pick(&[2, 4])));
    let cut = [3, 4, 6, 7, 8, 9].map(|i| (i, 100));
    assert_eq!(state(&project), expected(&cut, None));

    assert!(history.set_delay(&mut project, &pick(&[1, 2]), 250));
    let slow = [(3, 100), (4, 250), (6, 250), (7, 100), (8, 100), (9, 100)];
    assert_eq!(state(&project), expected(&slow, None));

    let crop = Crop {
        x: 10,
        y: 8,
        width: 40,
        height: 30,
    };
    assert!(history.set_crop(&mut project, Some(crop)));
    assert_eq!(state(&project), expected(&slow, Some(crop)));
    assert_eq!(project.output_size(), (40, 30));

    while project.frames.len() > 1 {
        assert!(history.remove(&mut project, &pick(&[0])));
    }
    assert!(!history.remove(&mut project, &pick(&[0])));
    let last = state(&project);
    assert_eq!(last, expected(&[(9, 100)], Some(crop)));

    while history.can_undo() {
        assert!(history.undo(&mut project));
    }
    assert_eq!(state(&project), initial);
    while history.can_redo() {
        assert!(history.redo(&mut project));
    }
    assert_eq!(state(&project), last);
}

/// 왼쪽 절반과 오른쪽 절반의 색이 다른 화면.
fn halves(width: u32, height: u32, left: [u8; 3], right: [u8; 3]) -> Vec<u8> {
    (0..height)
        .flat_map(|_| 0..width)
        .flat_map(|x| if x < width / 2 { left } else { right })
        .collect()
}

#[test]
fn cropped_project_reads_and_saves_only_the_area() {
    let dir = tempfile::tempdir().unwrap();
    let (width, height) = (64u32, 48u32);
    let inside: [[u8; 3]; 3] = [[220, 30, 40], [30, 180, 60], [20, 60, 210]];
    let pictures = inside.map(|color| halves(width, height, [240, 240, 240], color));
    let mut writer = ProjectWriter::create(dir.path(), width, height, 10).unwrap();
    for (index, picture) in pictures.iter().enumerate() {
        writer.add_frame(index as u64 * 100_000, picture).unwrap();
    }
    let mut project = writer.finish(300_000, None).unwrap();
    // 왼쪽 한 줄은 다른 색 영역에 걸쳐 있어 좌표가 어긋나면 드러난다.
    let crop = Crop {
        x: width / 2 - 1,
        y: 8,
        width: 24,
        height: 20,
    };
    assert!(EditHistory::default().set_crop(&mut project, Some(crop)));
    project.save(dir.path()).unwrap();

    let project = Project::load(dir.path()).unwrap();
    assert_eq!(project.output_size(), (24, 20));
    assert_eq!((project.width, project.height), (width, height));
    for (index, picture) in pictures.iter().enumerate() {
        let area: Vec<u8> = (8..28usize)
            .flat_map(|y| {
                let from = (y * width as usize + width as usize / 2 - 1) * 3;
                picture[from..from + 24 * 3].to_vec()
            })
            .collect();
        assert_eq!(project.read_frame(dir.path(), index).unwrap(), area);
    }

    let out = dir.path().join("out.gif");
    save_gif(dir.path(), &project, Quality::High, &out, &mut |_, _| {}).unwrap();
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(fs::File::open(&out).unwrap()).unwrap();
    assert_eq!((decoder.width(), decoder.height()), (24, 20));
    let mut canvas = [0u8; 24 * 20 * 4];
    let mut count = 0;
    while let Some(frame) = decoder.read_next_frame().unwrap() {
        for y in 0..usize::from(frame.height) {
            for x in 0..usize::from(frame.width) {
                let from = (y * usize::from(frame.width) + x) * 4;
                if frame.buffer[from + 3] == 0 {
                    continue;
                }
                let to = ((y + usize::from(frame.top)) * 24 + x + usize::from(frame.left)) * 4;
                canvas[to..to + 4].copy_from_slice(&frame.buffer[from..from + 4]);
            }
        }
        let center = (10 * 24 + 12) * 4;
        for channel in 0..3 {
            assert!(canvas[center + channel].abs_diff(inside[count][channel]) <= 12);
        }
        count += 1;
    }
    assert_eq!(count, 3);
}

#[test]
fn version_0_1_project_without_crop_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("project.json"),
        r#"{
  "version": 1,
  "width": 320,
  "height": 240,
  "fps": 15,
  "frames": [{ "file": "000001.qoi", "time_us": 0, "span_us": 66666, "delay_ms": 67 }],
  "audio": { "sample_rate": 48000, "channels": 2, "file": "audio.pcm" }
}"#,
    )
    .unwrap();

    let project = Project::load(dir.path()).unwrap();

    assert_eq!(project.crop, None);
    assert_eq!(project.output_size(), (320, 240));
}
