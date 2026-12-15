#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use model_preview::i18n::text;

mod appearance;
#[cfg(windows)]
mod desktop;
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
    let mut separate = false;
    let mut capture = None;
    let mut start_at = 0.0;
    let mut paths = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--new-window" {
            separate = true;
        } else if arg == "--capture" {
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
    #[cfg(windows)]
    let mut desktop = if capture.is_none() {
        let Some(instance) = desktop::Desktop::start(&paths, separate) else {
            return Ok(());
        };
        Some(instance)
    } else {
        None
    };
    let mut startup = Some(ui::Startup::new(paths));
    let size = if capture.is_some() && std::env::var_os("MODEL_PREVIEW_CAPTURE_COMPACT").is_some() {
        [620., 420.]
    } else {
        [1280., 800.]
    };
    let error_path = capture
        .as_ref()
        .map(|path| path.with_extension("error.txt"));
    if let Some(path) = error_path.clone() {
        std::panic::set_hook(Box::new(move |panic| {
            let _ = std::fs::write(&path, panic.to_string());
        }));
    }

    #[cfg(windows)]
    let gpu_acceleration = shell::gpu_acceleration();
    #[cfg(not(windows))]
    let gpu_acceleration = true;
    // The capture harness can exercise software rendering without changing user preferences.
    let mut gpu_acceleration = match capture
        .as_ref()
        .and_then(|_| std::env::var("MODEL_PREVIEW_CAPTURE_GPU").ok())
        .as_deref()
    {
        Some("off") => false,
        Some("on") => true,
        _ => gpu_acceleration,
    };
    // Try each path only when the previous device could not start. The initial
    // model keeps parsing across retries, and a fallback never changes preferences.
    let mut attempts = render_plan(gpu_acceleration, wgpu::Backends::from_env());
    let mut target = attempts.next().expect("at least one software path");
    let result = loop {
        let result = eframe::run_native(
            text().title,
            native_options(size, target),
            Box::new(|cc| {
                Ok(Box::new(ui::App::new(
                    cc,
                    startup.take().expect("app created once"),
                    capture.take(),
                    start_at,
                    started,
                    #[cfg(windows)]
                    desktop.take(),
                    #[cfg(windows)]
                    gpu_acceleration,
                )?))
            }),
        );
        if startup.is_none() || !matches!(result, Err(eframe::Error::Wgpu(_))) {
            break result;
        }
        if let Some(next) = attempts.next() {
            target = next;
            continue;
        }
        // Don't strand a user with an unavailable software driver and no way
        // to reach Settings. Never override an explicit opt-out silently.
        #[cfg(windows)]
        if !gpu_acceleration && capture.is_none() {
            if rfd::MessageDialog::new()
                .set_title(text().title)
                .set_description(text().gpu_retry)
                .set_buttons(rfd::MessageButtons::YesNo)
                .set_level(rfd::MessageLevel::Warning)
                .show()
                != rfd::MessageDialogResult::Yes
            {
                return Ok(());
            }
            gpu_acceleration = true;
            if let Err(error) = shell::set_gpu_acceleration(true) {
                rfd::MessageDialog::new()
                    .set_title(text().title)
                    .set_description(format!("{} {error}", text().gpu_save_failed))
                    .set_level(rfd::MessageLevel::Warning)
                    .show();
            }
            attempts = render_plan(true, wgpu::Backends::from_env());
            target = attempts.next().expect("hardware path enabled");
            continue;
        }
        break result;
    };
    if let Err(error) = &result {
        let message = if matches!(error, eframe::Error::Wgpu(_)) {
            format!("{}\n\n{error}", text().render_error)
        } else {
            error.to_string()
        };
        if let Some(path) = error_path {
            let _ = std::fs::write(path, message);
        } else {
            rfd::MessageDialog::new()
                .set_title(text().title)
                .set_description(message)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RenderTarget {
    backend: wgpu::Backends,
    software: bool,
}

fn render_plan(
    accelerated: bool,
    preference: Option<wgpu::Backends>,
) -> impl Iterator<Item = RenderTarget> {
    use wgpu::Backends as Api;
    let hardware = if preference == Some(Api::DX12) {
        [Api::DX12, Api::VULKAN]
    } else {
        [Api::VULKAN, Api::DX12]
    };
    // Prefer the Windows software rasterizer (WARP) for CPU rendering.
    hardware
        .into_iter()
        .filter(move |_| accelerated)
        .map(|backend| RenderTarget {
            backend,
            software: false,
        })
        .chain([Api::DX12, Api::VULKAN].map(|backend| RenderTarget {
            backend,
            software: true,
        }))
}

fn adapter_priority(kind: wgpu::DeviceType, software: bool) -> Option<u8> {
    use wgpu::DeviceType::*;
    if software {
        return (kind == Cpu).then_some(0);
    }
    match kind {
        DiscreteGpu => Some(0),
        IntegratedGpu => Some(1),
        VirtualGpu => Some(2),
        Other => Some(3),
        Cpu => None,
    }
}

fn native_options(size: [f32; 2], target: RenderTarget) -> eframe::NativeOptions {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = target.backend;
    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        adapters
            .iter()
            .filter(|adapter| surface.is_none_or(|s| adapter.is_surface_supported(s)))
            .filter_map(|adapter| {
                Some((
                    adapter_priority(adapter.get_info().device_type, target.software)?,
                    adapter,
                ))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, adapter)| adapter.clone())
            .ok_or_else(|| {
                if target.software {
                    text().cpu_error
                } else {
                    text().gpu_error
                }
                .to_owned()
            })
    }));
    let base_descriptor = setup.device_descriptor;
    setup.device_descriptor = Arc::new(move |adapter| {
        let mut descriptor = base_descriptor(adapter);
        descriptor.required_features |= adapter.features() & wgpu::Features::POLYGON_MODE_LINE;
        descriptor.required_limits.max_texture_dimension_2d =
            adapter.limits().max_texture_dimension_2d.min(16384);
        descriptor
    });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/model-quicklook.png"))
        .expect("could not decode the application icon");
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([620.0, 420.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 24,
        multisampling: render::samples(target.software),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod graphics_tests {
    use super::*;
    use wgpu::{Backends as Api, DeviceType::*};

    #[test]
    fn one_graphics_backend_at_a_time_with_a_fallback() {
        let routes = |preference| {
            render_plan(true, preference)
                .map(|r| (r.backend, r.software))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            routes(None),
            [
                (Api::VULKAN, false),
                (Api::DX12, false),
                (Api::DX12, true),
                (Api::VULKAN, true)
            ]
        );
        assert_eq!(routes(Some(Api::DX12))[0], (Api::DX12, false));
        assert_eq!(routes(Some(Api::DX12 | Api::VULKAN)), routes(None));
    }

    #[test]
    fn integrated_gpu_is_supported_and_cpu_is_a_real_fallback() {
        let choose = |on, devices: &[wgpu::DeviceType]| {
            render_plan(on, None).find_map(|r| {
                devices
                    .iter()
                    .copied()
                    .filter_map(|d| Some((adapter_priority(d, r.software)?, d)))
                    .min_by_key(|(rank, _)| *rank)
                    .map(|(_, d)| d)
            })
        };
        assert_eq!(
            choose(true, &[Cpu, IntegratedGpu, DiscreteGpu]),
            Some(DiscreteGpu)
        );
        assert_eq!(choose(true, &[Cpu, IntegratedGpu]), Some(IntegratedGpu));
        assert_eq!(choose(true, &[Cpu]), Some(Cpu));
        assert_eq!(choose(false, &[DiscreteGpu, IntegratedGpu, Cpu]), Some(Cpu));
        assert_eq!(choose(false, &[DiscreteGpu, VirtualGpu, Other]), None);
        assert_eq!(choose(true, &[]), None);
    }

    #[test]
    fn disabling_acceleration_never_probes_hardware_routes() {
        let paths = render_plan(false, Some(Api::VULKAN)).collect::<Vec<_>>();
        assert_eq!(paths[0].backend, Api::DX12);
        assert!(paths.iter().all(|path| path.software));
        assert_eq!(render::samples(true), 1);
        assert_eq!(render::samples(false), 4);
    }
}
