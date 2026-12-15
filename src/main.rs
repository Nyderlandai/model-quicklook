#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use model_preview::i18n::text;

mod appearance;
mod render;
#[cfg(windows)]
mod shell;
mod ui;

use std::{path::PathBuf, sync::Arc, time::Instant};

use eframe::{egui, egui_wgpu};

fn main() -> eframe::Result {
    #[cfg(windows)]
    if let Some(install) = match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|arg| arg.to_str())
    {
        Some("--install-shell") => Some(true),
        Some("--uninstall-shell") => Some(false),
        _ => None,
    } {
        if let Err(error) = shell::configure_installation(install) {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let mut capture = None;
    let mut start_at = 0.0;
    let mut paths = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--capture" {
            capture = args.next().map(PathBuf::from);
        } else if arg == "--at" {
            start_at = args
                .next()
                .and_then(|arg| arg.to_str()?.parse::<f32>().ok())
                .unwrap_or(0.0);
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    let started = Instant::now();
    #[cfg(windows)]
    {
        let language = capture
            .as_ref()
            .and_then(|_| std::env::var("MODEL_PREVIEW_CAPTURE_LANGUAGE").ok())
            .map(|code| shell::LanguageChoice::from_code(&code))
            .unwrap_or_else(shell::language);
        language.resolve().activate();
    }
    let mut setup = egui_wgpu::WgpuSetupCreateNew::default();
    let base_descriptor = setup.device_descriptor;
    setup.device_descriptor = Arc::new(move |adapter| {
        let mut descriptor = base_descriptor(adapter);
        descriptor.required_features |= adapter.features() & wgpu::Features::POLYGON_MODE_LINE;
        descriptor.required_limits.max_texture_dimension_2d =
            adapter.limits().max_texture_dimension_2d.min(16384);
        descriptor
    });
    setup.instance_descriptor.backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/model-quicklook.png"))
        .expect("could not decode the application icon");
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([620.0, 420.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 24,
        multisampling: render::MSAA,
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        ..Default::default()
    };
    let error_path = capture
        .as_ref()
        .map(|path| path.with_extension("error.txt"));
    if let Some(path) = error_path.clone() {
        std::panic::set_hook(Box::new(move |panic| {
            let _ = std::fs::write(&path, panic.to_string());
        }));
    }
    let result = eframe::run_native(
        text().title,
        native,
        Box::new(move |cc| {
            Ok(Box::new(ui::App::new(
                cc, paths, capture, start_at, started,
            )?))
        }),
    );
    if let Err(error) = &result {
        if let Some(path) = error_path {
            let _ = std::fs::write(path, error.to_string());
        } else {
            rfd::MessageDialog::new()
                .set_title(text().title)
                .set_description(error.to_string())
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
    result
}
