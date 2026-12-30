use audio_router::app::AudioRouterApp;
use std::path::PathBuf;

fn main() {
    let mut screenshot = None;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" && i + 1 < args.len() {
            screenshot = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else {
            eprintln!("Unknown or incomplete argument: {}", args[i]);
            std::process::exit(2);
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1260.0, 800.0])
            .with_min_inner_size([960.0, 680.0])
            .with_title("Sonar — Audio Router"),
        ..Default::default()
    };

    if let Err(error) = eframe::run_native(
        "Sonar — Audio Router",
        options,
        Box::new(move |_| Ok(Box::new(AudioRouterApp::new(screenshot)))),
    ) {
        eprintln!("Audio Router could not start: {error}");
        std::process::exit(1);
    }
}
