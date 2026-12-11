#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui;
use evades_rust::{app, assets, credentials::AppPaths, settings};
use settings::{Backend, Config};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
struct Cli {
    backend: Option<Backend>,
    data_dir: Option<PathBuf>,
    smoke: Option<u32>,
    fixture: bool,
    help: bool,
}
impl Cli {
    fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, &'static str> {
        let mut args = args.into_iter();
        let mut cli = Self::default();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--backend") => {
                    cli.backend = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                        Some("vulkan") => Backend::Vulkan,
                        Some("opengl" | "gl") => Backend::Opengl,
                        _ => return Err("--backend requires vulkan or opengl"),
                    });
                }
                Some("--data-dir") => {
                    let value = args
                        .next()
                        .filter(|s| !s.is_empty())
                        .ok_or("--data-dir requires a directory")?;
                    cli.data_dir = Some(value.into());
                }
                Some("--smoke-frames") => {
                    cli.smoke = Some(
                        args.next()
                            .and_then(|s| s.to_str()?.parse::<u32>().ok())
                            .filter(|n| *n > 0)
                            .ok_or("--smoke-frames requires a positive frame count")?,
                    );
                }
                Some("--render-fixture") => cli.fixture = true,
                Some("--help" | "-h") => cli.help = true,
                _ => return Err("unknown option (use --help)"),
            }
        }
        Ok(cli)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse(std::env::args_os().skip(1))?;
    if cli.help {
        println!(
            "Evades Rust\n  --backend vulkan|opengl\n  --data-dir DIRECTORY\n  --smoke-frames N       offline UI smoke test; no account/session access\n  --render-fixture       offline protocol/scene viewer\nGraphics API and VSync can also be changed in Settings > Client."
        );
        return Ok(());
    }
    let catalog = assets::Catalog::load()?;
    let paths = AppPaths::new(cli.data_dir.unwrap_or_else(settings::data_dir))?;
    let mut config = Config::load(&paths.directory.join("settings.json"), &catalog.settings);
    if let Some(backend) = cli.backend {
        config.backend = backend;
    }
    let backend = config.backend;
    let options = native_options(&config);
    let restart = Arc::new(AtomicBool::new(false));
    let restart_requested = restart.clone();
    let data_dir = paths.directory.clone();
    let result = eframe::run_native(
        "Evades Rust",
        options,
        Box::new(move |cc| {
            if let Some(state) = &cc.wgpu_render_state {
                let gpu = state.adapter.get_info();
                println!("GPU backend={:?} device={}", gpu.backend, gpu.name);
            } else {
                println!("GPU backend=OpenGL (glow/glutin)");
            }
            if cli.fixture {
                let atlas = assets::Atlas::load(&cc.egui_ctx, &catalog);
                let mut frame = evades_rust::proto::decode_frame(include_bytes!(
                    "../tests/fixtures/frame_v4.bin"
                ))
                .map_err(|e| e.to_string())?;
                let mut world = evades_rust::world::World::default();
                world.apply(&mut frame);
                Ok(Box::new(FixtureViewer {
                    catalog,
                    atlas,
                    config,
                    world,
                    scene: evades_rust::view::Scene::default(),
                    smoke: cli.smoke,
                    frames: 0,
                }))
            } else {
                Ok(Box::new(app::App::new(
                    cc,
                    catalog,
                    config,
                    paths,
                    restart_requested,
                    cli.smoke,
                )))
            }
        }),
    );
    if let Err(error) = result {
        let message = format!("{} startup failed:\n{error}", backend.name());
        eprintln!("{message}");
        if cli.smoke.is_none() {
            let retry = backend == Backend::Vulkan;
            if startup_dialog(&message, retry) && retry {
                restart_process(&data_dir, Some(Backend::Opengl), cli.fixture)?;
                return Ok(());
            }
        }
        return Err(error.into());
    }
    if restart.load(Ordering::Relaxed) && cli.smoke.is_none() && !cli.fixture {
        // Do not forward the old --backend override: the UI saved the new API.
        restart_process(&data_dir, None, false)?;
    }
    Ok(())
}

fn native_options(config: &Config) -> eframe::NativeOptions {
    let mut wgpu_options = eframe::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        // Never silently substitute Direct3D for the selected Vulkan backend.
        setup.instance_descriptor.backends = eframe::wgpu::Backends::VULKAN;
        let descriptor = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut descriptor = descriptor(adapter);
            descriptor.memory_hints = eframe::wgpu::MemoryHints::MemoryUsage;
            descriptor
        });
    }
    wgpu_options.surface.present_mode = if config.vsync {
        eframe::wgpu::PresentMode::AutoVsync
    } else {
        eframe::wgpu::PresentMode::AutoNoVsync
    };
    eframe::NativeOptions {
        renderer: match config.backend {
            Backend::Vulkan => eframe::Renderer::Wgpu,
            Backend::Opengl => eframe::Renderer::Glow,
        },
        wgpu_options,
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: config.vsync,
            ..Default::default()
        },
        viewport: egui::ViewportBuilder::default()
            .with_title("Evades — Rust")
            .with_inner_size([config.width, config.height])
            .with_min_inner_size([640., 360.])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/branding/icon.png"))
                    .expect("bundled application icon"),
            ),
        ..Default::default()
    }
}
fn restart_arguments(data_dir: &Path, backend: Option<Backend>, fixture: bool) -> Vec<OsString> {
    let mut args = vec!["--data-dir".into(), data_dir.as_os_str().to_owned()];
    if let Some(backend) = backend {
        args.push("--backend".into());
        args.push(
            match backend {
                Backend::Vulkan => "vulkan",
                Backend::Opengl => "opengl",
            }
            .into(),
        );
    }
    if fixture {
        args.push("--render-fixture".into());
    }
    args
}
fn restart_process(
    data_dir: &Path,
    backend: Option<Backend>,
    fixture: bool,
) -> std::io::Result<()> {
    // This restarts this executable only; networking never needs another process.
    std::process::Command::new(std::env::current_exe()?)
        .args(restart_arguments(data_dir, backend, fixture))
        .spawn()?;
    Ok(())
}
#[cfg(windows)]
fn startup_dialog(message: &str, offer_opengl: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_YESNO, MessageBoxW,
    };
    let text = if offer_opengl {
        format!("{message}\n\nRestart using OpenGL?")
    } else {
        message.to_owned()
    };
    let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "Evades Rust".encode_utf16().chain(Some(0)).collect();
    let flags = if offer_opengl {
        MB_YESNO | MB_ICONWARNING
    } else {
        MB_OK | MB_ICONERROR
    };
    // Both buffers remain alive and NUL-terminated for this synchronous OS call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), flags) == IDYES }
}
#[cfg(not(windows))]
fn startup_dialog(_message: &str, _offer_opengl: bool) -> bool {
    eprintln!("Try --backend opengl if Vulkan is unavailable.");
    false
}

/// Explicit offline viewer; never constructs App or opens credentials/sessions.
struct FixtureViewer {
    catalog: assets::Catalog,
    atlas: assets::Atlas,
    config: Config,
    world: evades_rust::world::World,
    scene: evades_rust::view::Scene,
    smoke: Option<u32>,
    frames: u32,
}
impl eframe::App for FixtureViewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frames += 1;
        self.world.tick(1. / 60.);
        self.scene.paint(
            ui.painter(),
            ui.max_rect(),
            &self.world,
            &self.catalog,
            &self.atlas,
            &self.config,
            f64::from(self.frames) / 60.,
        );
        ui.label(format!(
            "{} | offline protocol/scene fixture",
            self.config.backend.name()
        ));
        if self.smoke.is_some_and(|n| self.frames >= n) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Result<Cli, &'static str> {
        Cli::parse(values.iter().map(OsString::from))
    }
    #[test]
    fn default_launch_is_native_ui_not_fixture() {
        let cli = args(&[]).unwrap();
        assert!(!cli.fixture && !cli.help && cli.smoke.is_none() && cli.backend.is_none());
    }
    #[test]
    fn backend_and_offline_modes_are_explicit() {
        let cli = args(&[
            "--backend",
            "opengl",
            "--render-fixture",
            "--smoke-frames",
            "8",
        ])
        .unwrap();
        assert_eq!(cli.backend, Some(Backend::Opengl));
        assert!(cli.fixture);
        assert_eq!(cli.smoke, Some(8));
        assert_eq!(
            args(&["--backend", "vulkan"]).unwrap().backend,
            Some(Backend::Vulkan)
        );
    }
    #[test]
    fn rejects_bad_options_without_echoing_arbitrary_argument_values() {
        for values in [
            &["--backend"][..],
            &["--backend", "dx12"],
            &["--data-dir"],
            &["--smoke-frames", "0"],
            &["--smoke-frames", "bad"],
            &["--password", "not-a-secret-fixture"],
        ] {
            assert!(args(values).is_err());
        }
        assert!(args(&["--help"]).unwrap().help);
    }
    #[test]
    fn renderer_restart_keeps_data_directory_but_not_old_backend_override() {
        let dir = Path::new("custom data/雪");
        let cli = Cli::parse(restart_arguments(dir, None, false)).unwrap();
        assert_eq!(cli.data_dir.as_deref(), Some(dir));
        assert_eq!(cli.backend, None);
        let fallback = Cli::parse(restart_arguments(dir, Some(Backend::Opengl), true)).unwrap();
        assert_eq!(fallback.backend, Some(Backend::Opengl));
        assert!(
            fallback.fixture,
            "an offline viewer must stay offline after an API fallback"
        );
    }
    #[test]
    fn graphics_options_restrict_vulkan_and_configure_both_vsync_paths() {
        for vsync in [false, true] {
            let config = Config {
                vsync,
                backend: Backend::Vulkan,
                ..Config::default()
            };
            let opts = native_options(&config);
            assert_eq!(opts.renderer, eframe::Renderer::Wgpu);
            assert_eq!(opts.glow_options.vsync, vsync);
            let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = opts.wgpu_options.wgpu_setup
            else {
                panic!("expected native adapter setup")
            };
            assert_eq!(
                setup.instance_descriptor.backends,
                eframe::wgpu::Backends::VULKAN
            );
        }
        assert_eq!(
            native_options(&Config {
                backend: Backend::Opengl,
                ..Config::default()
            })
            .renderer,
            eframe::Renderer::Glow
        );
    }
}
