//! Offline tests use synthetic accounts, input events and isolated directories.
use super::*;
use super::{gameplay::*, session::*, ui::*, window::*};
use crate::assets::abilities::ABILITIES;
mod heroes;
mod hud;
mod lifecycle;
mod menus;
mod session;

pub(in crate::app) fn synthetic_app() -> (App, egui::Context, tempfile::TempDir) {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::load().unwrap();
    let config = Config {
        game: catalog
            .settings
            .iter()
            .map(|s| (s.name.clone(), s.default.clone()))
            .collect(),
        ..Config::default()
    };
    let app = App::new(
        &cc,
        catalog,
        config,
        AppPaths::new(dir.path()).unwrap(),
        Arc::new(AtomicBool::new(false)),
        Some(u32::MAX),
    );
    (app, ctx, dir)
}

pub(in crate::app) fn flush_textures(ctx: &egui::Context) {
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
}

pub(in crate::app) fn menu_input(width: f32, height: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, height),
        )),
        focused: true,
        ..Default::default()
    }
}

pub(in crate::app) fn id_clash_in_shape(shape: &egui::Shape) -> bool {
    match shape {
        egui::Shape::Text(text) => ["Double use of", "First use of", "Second use of"]
            .iter()
            .any(|part| text.galley.job.text.contains(part)),
        egui::Shape::Vec(shapes) => shapes.iter().any(id_clash_in_shape),
        _ => false,
    }
}

pub(in crate::app) fn paste_into_menu(
    app: &mut App,
    ctx: &egui::Context,
    id: &'static str,
    text: &str,
) {
    let mut frame = eframe::Frame::_new_kittest();
    let mut output = ctx.run_ui(menu_input(900., 1000.), |ui| {
        eframe::App::ui(app, ui, &mut frame)
    });
    output.textures_delta.clear();
    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique(id)));
    let mut raw = menu_input(900., 1000.);
    raw.events.push(egui::Event::Paste(text.to_owned()));
    let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
    output.textures_delta.clear();
}

pub(in crate::app) fn pressed_key(key: egui::Key) -> egui::RawInput {
    let mut raw = egui::RawInput::default();
    raw.events.push(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    raw
}
