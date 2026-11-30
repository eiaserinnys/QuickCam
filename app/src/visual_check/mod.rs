//! 화면을 PNG로 남기고 조작(초점, Tab, Esc, 넘침, 실패 상태, 끌기)을 잰다.
//! egui 화면과 편집기는 egui_kittest로, Win32 틀과 덮개는 실제로 띄워 입력을 넣고 화면을 찍는다.

pub mod bar_drags;
mod desktop;
mod editor_operations;
mod editor_pixels;
mod editor_scenes;
mod egui_screens;
mod pixels;
mod polish;
mod probe;

use std::fs;
use std::path::Path;

use anyhow::{Result, bail};

use crate::script::{Checks, Script, record};

fn step(checks: &Checks, name: &str, result: Result<()>) {
    if let Err(error) = result {
        record(checks, name, false, format!("{error:#}"));
    }
}

fn write_report(folder: &Path, checks: &Checks) -> Result<usize> {
    let checks = checks.lock().expect("checks").clone();
    let failed = checks.iter().filter(|check| !check.passed).count();
    let mut text = String::from("# visual-check 결과\n\n");
    text.push_str(&format!(
        "전체 {}개 중 실패 {failed}개\n\n| 확인 | 결과 | 잰 값 |\n|---|---|---|\n",
        checks.len()
    ));
    for check in &checks {
        text.push_str(&format!(
            "| {} | {} | {} |\n",
            check.name,
            if check.passed { "통과" } else { "실패" },
            check.note.replace('|', "/").replace('\n', " ")
        ));
    }
    fs::write(folder.join("checks.md"), text)?;
    Ok(failed)
}

pub fn run(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    let checks = Checks::default();
    let panics = folder.join("panic.txt");
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("{info}");
        let _ = fs::write(&panics, info.to_string());
    }));
    step(
        &checks,
        "egui 화면",
        egui_screens::scenes_to_png(folder, &checks),
    );
    step(
        &checks,
        "egui 조작",
        egui_screens::operations(folder, &checks),
    );
    step(
        &checks,
        "편집기 화면",
        editor_scenes::scenes_to_png(folder, &checks),
    );
    step(
        &checks,
        "편집기 조작",
        editor_operations::operations(folder, &checks),
    );
    step(&checks, "화면 다듬기", polish::checks(folder, &checks));
    step(
        &checks,
        "녹화 틀",
        desktop::frame_operations(folder, &checks),
    );
    step(
        &checks,
        "고르기 덮개",
        desktop::overlay_operations(folder, &checks),
    );
    write_report(folder, &checks)?;
    // 실제 앱의 이벤트 루프는 이 프로세스에서 한 번만 만들 수 있어 마지막에 돈다.
    let script = Script::new(folder.to_owned(), checks.clone());
    step(&checks, "실제 앱", crate::launch(Some(Box::new(script))));
    let failed = write_report(folder, &checks)?;
    if failed > 0 {
        bail!("확인 {failed}개가 실패했습니다. checks.md를 보세요.");
    }
    Ok(())
}
