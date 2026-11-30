//! egui 화면을 egui_kittest로 그려 남기고 초점, Tab, Esc, 넘침을 잰다.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result};
use egui::{Key, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use quickcam_core::Quality;

use crate::bar::{self, BarAction, BarFocus, BarMode, BarModel};
use crate::save_view::{self, Format, SaveAction, SaveFocus, SaveModel, Stage};
use crate::script::{Checks, record};
use crate::theme;

/// egui_kittest가 내용 둘레에 두는 여백.
const MARGIN: f32 = 8.0;

enum Scene {
    Bar(BarModel, Vec<BarAction>),
    Save(Box<SaveModel>, Vec<SaveAction>),
}

struct State {
    scene: Scene,
    size: Vec2,
}

fn draw(ui: &mut egui::Ui, state: &mut State) {
    let behind = match state.scene {
        Scene::Bar(..) => egui::Color32::from_rgb(0x8a, 0x93, 0xa0),
        Scene::Save(..) => theme::BACKGROUND,
    };
    let screen = ui.ctx().viewport_rect();
    ui.painter()
        .with_clip_rect(screen)
        .rect_filled(screen, 0.0, behind);
    match &mut state.scene {
        Scene::Bar(model, actions) => {
            let (size, new) = bar::show(ui, model);
            state.size = size;
            actions.extend(new);
        }
        Scene::Save(model, actions) => {
            if model.preview.is_none() {
                model.preview = Some(sample_picture(ui.ctx()));
            }
            let (height, new) = save_view::show(ui, model);
            state.size = vec2(theme::SAVE_WIDTH, height);
            actions.extend(new);
        }
    }
}

/// 미리보기 자리에 넣을 화면 모양 그림.
fn sample_picture(context: &egui::Context) -> egui::TextureHandle {
    let size = [640, 360];
    let pixels = (0..size[0] * size[1])
        .map(|i| {
            let (x, y) = (i % size[0], i / size[0]);
            if y < 32 {
                egui::Color32::from_rgb(0x2b, 0x2f, 0x38)
            } else if x < 160 {
                egui::Color32::from_rgb(0x3d, 0x59, 0x80)
            } else if (y / 24) % 2 == 0 && x < 560 {
                egui::Color32::from_rgb(0xc9, 0xd1, 0xdc)
            } else {
                egui::Color32::from_rgb(0xf4, 0xf5, 0xf7)
            }
        })
        .collect();
    context.load_texture(
        "sample",
        egui::ColorImage::new(size, pixels),
        egui::TextureOptions::LINEAR,
    )
}

fn harness(scene: Scene, scale: f32) -> Harness<'static, State> {
    let state = State {
        scene,
        size: Vec2::ZERO,
    };
    let mut harness = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_pixels_per_point(scale)
        .with_theme(egui::Theme::Light)
        .with_context_setup(|context| theme::install(context).expect("fonts"))
        .wgpu()
        .build_ui_state(draw, state);
    harness.run_steps(3);
    let size = harness.state().size + Vec2::splat(2.0 * MARGIN);
    harness.set_size(size);
    harness.run_steps(3);
    harness
}

fn bar_model(mode: BarMode) -> BarModel {
    BarModel {
        mode,
        window_target: false,
        size_text: ["960".into(), "540".into()],
        fps: 30,
        audio: true,
        focus: None,
    }
}

fn save_model(stage: Stage) -> Box<SaveModel> {
    Box::new(SaveModel {
        stage,
        format: Format::Mp4,
        quality: Quality::High,
        estimate: Some(12_340_000),
        summary: "00:12 · 960×540".into(),
        audio_missing: false,
        preview: None,
        confirm_discard: false,
        focus: None,
    })
}

fn scenes() -> Vec<(&'static str, Scene)> {
    let bar = |mode| Scene::Bar(bar_model(mode), Vec::new());
    let save = |stage| Scene::Save(save_model(stage), Vec::new());
    let recording = |paused| BarMode::Recording {
        elapsed: Duration::from_secs(if paused { 5999 } else { 12 }),
        paused,
    };
    let long_name = format!("퀵캠-{}.mp4", "아주-긴-파일-이름-".repeat(20));
    let long_reason = "지정된 경로에 파일을 만들 수 없습니다. ".repeat(10);

    let mut window = bar_model(BarMode::Ready);
    window.window_target = true;
    window.audio = false;
    window.size_text = ["3840".into(), "2160".into()];
    let mut gif = save_model(Stage::Ready);
    gif.format = Format::Gif;
    gif.quality = Quality::Low;
    gif.estimate = Some(840_000);
    let mut estimating = save_model(Stage::Ready);
    estimating.format = Format::Gif;
    estimating.estimate = None;
    let mut silent = save_model(Stage::Ready);
    silent.audio_missing = true;
    let mut confirm = save_model(Stage::Ready);
    confirm.confirm_discard = true;

    vec![
        ("bar-ready", bar(BarMode::Ready)),
        ("bar-window", Scene::Bar(window, Vec::new())),
        ("bar-recording", bar(recording(false))),
        ("bar-paused", bar(recording(true))),
        (
            "bar-error",
            bar(BarMode::Error(format!(
                "녹화를 시작하지 못했습니다: {long_reason}"
            ))),
        ),
        ("save-ready", save(Stage::Ready)),
        ("save-gif", Scene::Save(gif, Vec::new())),
        ("save-estimating", Scene::Save(estimating, Vec::new())),
        ("save-silent", Scene::Save(silent, Vec::new())),
        ("save-saving", save(Stage::Saving(0.42))),
        ("save-saved", save(Stage::Saved(long_name))),
        ("save-failed", save(Stage::Failed(long_reason))),
        ("save-confirm", Scene::Save(confirm, Vec::new())),
    ]
}

/// 창 밖으로 나간 요소와 서로 겹친 단추를 찾는다.
fn layout_problems(harness: &Harness<'_, State>) -> Vec<String> {
    let bounds =
        egui::Rect::from_min_size(egui::pos2(MARGIN, MARGIN), harness.state().size).expand(0.5);
    let mut problems = Vec::new();
    let mut buttons: Vec<(String, egui::Rect)> = Vec::new();
    let mut found = 0;
    for node in harness.root().query_all_by(|_| true) {
        let data = node.accesskit_node();
        let Some(label) = data.label().or_else(|| data.value()) else {
            continue;
        };
        let rect = node.rect();
        found += 1;
        if !bounds.contains_rect(rect) {
            problems.push(format!("창 밖: {label} {rect:?}"));
        }
        if rect.width() < 1.0 || rect.height() < 1.0 {
            problems.push(format!("크기 0: {label}"));
        }
        use egui::accesskit::Role;
        if matches!(
            data.role(),
            Role::Button | Role::RadioButton | Role::CheckBox
        ) {
            for (other, taken) in &buttons {
                if taken.shrink(0.5).intersects(rect.shrink(0.5)) {
                    problems.push(format!("겹침: {label} / {other}"));
                }
            }
            buttons.push((label, rect));
        }
    }
    if found == 0 {
        problems.push("요소를 하나도 찾지 못했습니다".into());
    }
    problems
}

fn file_name(name: &str, scale: f32) -> String {
    if scale == 1.0 {
        format!("{name}.png")
    } else {
        format!("{name}@150.png")
    }
}

fn picture(harness: &mut Harness<'_, State>, scale: f32, path: &Path) -> Result<()> {
    let image = harness.render().map_err(anyhow::Error::msg)?;
    // 저장 창은 둘레 여백을 잘라 실제 창 안쪽만 남기고, 막대는 바탕을 조금 남긴다.
    let image = match harness.state().scene {
        Scene::Bar(..) => image,
        Scene::Save(..) => {
            let edge = (MARGIN * scale) as u32;
            let size = harness.state().size * scale;
            image::imageops::crop_imm(&image, edge, edge, size.x as u32, size.y as u32).to_image()
        }
    };
    image.save(path)?;
    Ok(())
}

pub fn scenes_to_png(folder: &Path, checks: &Checks) -> Result<()> {
    for scale in [1.0, 1.5] {
        for (name, scene) in scenes() {
            let mut harness = harness(scene, scale);
            let file = file_name(name, scale);
            picture(&mut harness, scale, &folder.join(&file))?;
            let problems = layout_problems(&harness);
            record(
                checks,
                &format!("16 넘침과 겹침: {file}"),
                problems.is_empty(),
                problems.join("; "),
            );
        }
    }
    Ok(())
}

fn focused_label(harness: &Harness<'_, State>) -> String {
    harness
        .root()
        .query_all_by(|node| node.is_focused())
        .find_map(|node| {
            let data = node.accesskit_node();
            data.label().or_else(|| data.value())
        })
        .unwrap_or_default()
}

fn tab_order(harness: &mut Harness<'_, State>, count: usize) -> Vec<String> {
    (0..count)
        .map(|_| {
            harness.key_press(Key::Tab);
            harness.run_steps(2);
            focused_label(harness)
        })
        .collect()
}

fn ring_against_fill(harness: &mut Harness<'_, State>, scale: f32) -> Result<(bool, String)> {
    let button = harness
        .root()
        .query_all_by(|node| node.is_focused())
        .map(|node| node.rect())
        .next()
        .context("초점 받은 단추가 없습니다")?;
    let image = harness.render().map_err(anyhow::Error::msg)?;
    let pixel = |value: f32| (value * scale) as u32;
    let outside = [
        (pixel(button.left()) - 1, pixel(button.center().y)),
        (pixel(button.center().x), pixel(button.top()) - 1),
    ]
    .map(|(x, y)| image.get_pixel(x, y).0);
    let fill = theme::ACCENT.to_array();
    let visible = outside
        .iter()
        .all(|color| (0..3).any(|c| color[c].abs_diff(fill[c]) > 64));
    let note = format!("왼쪽과 위 바깥 화소 {outside:?}, 단추 바탕 {fill:?}");
    Ok((visible, note))
}

fn focus_cases() -> [(&'static str, Scene, &'static str); 6] {
    [
        (
            "막대를 다시 보였을 때",
            {
                let mut model = bar_model(BarMode::Ready);
                model.focus = Some(BarFocus::Record);
                Scene::Bar(model, Vec::new())
            },
            "녹화",
        ),
        (
            "영역을 고르고 돌아왔을 때",
            {
                let mut model = bar_model(BarMode::Ready);
                model.focus = Some(BarFocus::Region);
                Scene::Bar(model, Vec::new())
            },
            "영역",
        ),
        (
            "저장 창을 열었을 때",
            focused_save(Stage::Ready, SaveFocus::Save, false),
            "저장",
        ),
        (
            "저장을 마쳤을 때",
            focused_save(Stage::Saved("a.mp4".into()), SaveFocus::OpenFolder, false),
            "폴더 열기",
        ),
        (
            "저장에 실패했을 때",
            focused_save(Stage::Failed("까닭".into()), SaveFocus::Retry, false),
            "다시 시도",
        ),
        (
            "버릴지 물을 때",
            focused_save(Stage::Ready, SaveFocus::Keep, true),
            "돌아가기",
        ),
    ]
}

pub fn operations(folder: &Path, checks: &Checks) -> Result<()> {
    for scale in [1.0, 1.5] {
        for (index, (when, scene, expected)) in focus_cases().into_iter().enumerate() {
            let mut harness = harness(scene, scale);
            let file = file_name(&format!("focus-{index}"), scale);
            picture(&mut harness, scale, &folder.join(&file))?;
            if scale == 1.0 {
                let focused = focused_label(&harness);
                record(
                    checks,
                    &format!("14 초점: {when}"),
                    focused == expected,
                    format!("초점 `{focused}`"),
                );
            }
            if index == 0 || index == 2 {
                let (visible, note) = ring_against_fill(&mut harness, scale)?;
                record(checks, &format!("14 초점 고리: {file}"), visible, note);
            }
        }
        let recording = BarMode::Recording {
            elapsed: Duration::from_secs(12),
            paused: false,
        };
        let mut stop = harness(Scene::Bar(bar_model(recording), Vec::new()), scale);
        tab_order(&mut stop, 2);
        picture(
            &mut stop,
            scale,
            &folder.join(file_name("focus-stop", scale)),
        )?;
    }

    let mut bar = harness(Scene::Bar(bar_model(BarMode::Ready), Vec::new()), 1.0);
    let expected = [
        "영역",
        "창",
        "가로",
        "세로",
        "10",
        "15",
        "20",
        "30",
        "60",
        "PC 소리",
        "녹화",
        "닫기",
    ];
    let order = tab_order(&mut bar, expected.len());
    record(
        checks,
        "15 Tab 순서: 조작 막대",
        order == expected,
        order.join(" → "),
    );
    let mut save = harness(Scene::Save(save_model(Stage::Ready), Vec::new()), 1.0);
    let expected = ["MP4", "GIF", "높음", "보통", "낮음", "저장"];
    let order = tab_order(&mut save, expected.len());
    record(
        checks,
        "15 Tab 순서: 저장 창",
        order == expected,
        order.join(" → "),
    );

    let escapes: [(&str, Scene, Vec<SaveAction>); 3] = [
        (
            "저장 창",
            Scene::Save(save_model(Stage::Ready), Vec::new()),
            vec![SaveAction::Close],
        ),
        (
            "버리기 확인",
            focused_save(Stage::Ready, SaveFocus::Keep, true),
            vec![SaveAction::Keep],
        ),
        (
            "저장 중",
            Scene::Save(save_model(Stage::Saving(0.5)), Vec::new()),
            Vec::new(),
        ),
    ];
    for (when, scene, expected) in escapes {
        let mut harness = harness(scene, 1.0);
        harness.key_press(Key::Escape);
        harness.run_steps(2);
        let Scene::Save(_, actions) = &harness.state().scene else {
            continue;
        };
        record(
            checks,
            &format!("15 Esc: {when}"),
            *actions == expected,
            format!("{actions:?}"),
        );
    }

    let mut error = harness(
        Scene::Bar(bar_model(BarMode::Error("까닭".into())), Vec::new()),
        1.0,
    );
    error.key_press(Key::Escape);
    error.run_steps(2);
    if let Scene::Bar(_, actions) = &error.state().scene {
        record(
            checks,
            "15 Esc: 막대의 실패 안내",
            actions == &[BarAction::DismissError],
            format!("{actions:?}"),
        );
    }

    let mut failed = harness(
        Scene::Save(save_model(Stage::Failed("까닭".into())), Vec::new()),
        1.0,
    );
    failed.get_by_label("다시 시도").click();
    failed.run_steps(2);
    if let Scene::Save(_, actions) = &failed.state().scene {
        record(
            checks,
            "17 실패 상태에서 다시 시도",
            actions == &[SaveAction::Save],
            format!("{actions:?}"),
        );
    }
    Ok(())
}

fn focused_save(stage: Stage, focus: SaveFocus, confirm: bool) -> Scene {
    let mut model = save_model(stage);
    model.focus = Some(focus);
    model.confirm_discard = confirm;
    Scene::Save(model, Vec::new())
}
