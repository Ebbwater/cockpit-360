#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use clap::Parser;
use cockpit_ui::{CliArgs, CockpitApp, window_icon_data};

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = CliArgs::parse();
    let launch = match args.into_launch_target() {
        Ok(target) => target,
        Err(err) => {
            eprintln!("cockpit-360: {err}");
            std::process::exit(2);
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("net.ebbwater.cockpit360")
            .with_icon(Arc::new(window_icon_data()))
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([540.0, 400.0])
            .with_title("Cockpit 360"),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        "Cockpit 360",
        options,
        Box::new(move |_cc| Ok(Box::new(CockpitApp::new(launch)))),
    )
}
