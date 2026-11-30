//! 퀵캠. 인자 없이 켜면 녹화 앱, `--selftest`, `--visual-check`, `--measure`는 CI용이다.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod bar;
#[cfg(windows)]
mod bar_gesture;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod measure;
#[cfg(windows)]
mod recorder_app;
#[cfg(windows)]
mod save_session;
#[cfg(windows)]
mod save_view;
#[cfg(windows)]
mod script;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod visual_check;
#[cfg(windows)]
mod widgets;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;

    quickcam_win::init_process();
    let mut arguments = std::env::args_os().skip(1);
    let command = arguments.next();
    let folder = arguments.next().map(PathBuf::from);
    let result = match (command.as_deref().and_then(|c| c.to_str()), folder) {
        (Some("--selftest"), Some(folder)) => selftest::run(&folder),
        (Some("--visual-check"), Some(folder)) => visual_check::run(&folder),
        (Some("--measure"), Some(folder)) => measure::run(&folder, arguments.collect()),
        (Some("--testbed"), Some(scene)) => measure::testbed(&scene, arguments.collect()),
        _ => launch(None),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn launch(script: Option<Box<dyn script::Drive>>) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("퀵캠")
            .with_inner_size([700.0, theme::BAR_HEIGHT])
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_always_on_top(),
        ..Default::default()
    };
    let scripted = script.is_some();
    let started = eframe::run_native(
        "QuickCam",
        options,
        Box::new(move |context| {
            Ok(Box::new(recorder_app::QuickCam::new(
                context.egui_ctx.clone(),
                script,
            )?))
        }),
    );
    if let Err(error) = started {
        if !scripted {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("퀵캠")
                .set_description(format!("퀵캠을 열지 못했습니다.\n{error}"))
                .show();
        }
        anyhow::bail!("{error}");
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("퀵캠은 윈도우에서만 동작합니다.");
}
