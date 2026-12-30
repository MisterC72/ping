#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use audio_router::app::AudioRouterApp;
use audio_router::system;
use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    let mut screenshot = None;
    let mut minimized = false;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                screenshot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--minimized" => {
                minimized = true;
                i += 1;
            }
            other => {
                eprintln!("Unknown or incomplete argument: {other}");
                std::process::exit(2);
            }
        }
    }
    if screenshot.is_some() {
        minimized = false;
    }

    let icon = egui::IconData { rgba: system::icon_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1260.0, 800.0])
            .with_min_inner_size([960.0, 680.0])
            .with_title("Sonar — Audio Router")
            .with_icon(Arc::new(icon))
            .with_visible(!minimized),
        ..Default::default()
    };

    if let Err(error) = eframe::run_native(
        "Sonar — Audio Router",
        options,
        Box::new(move |cc| Ok(Box::new(AudioRouterApp::new(cc, screenshot, minimized)))),
    ) {
        eprintln!("Audio Router could not start: {error}");
        std::process::exit(1);
    }
}
