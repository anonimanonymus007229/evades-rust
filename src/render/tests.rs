use super::entities::gem_tier;
use super::*;
#[test]
fn entity_properties_keep_explicit_defaults_and_clear_scratch() {
    let mut entity = Entity::default();
    entity.set(Entity::FIELD_ID);
    entity.set(Entity::FIELD_REMOVED);
    entity.set(Entity::FIELD_X);
    let mut text = String::from("stale");
    entity.property_text(&mut text);
    assert_eq!(text, "id: 0\nremoved: false\nx: 0.0\n");
    Entity::default().property_text(&mut text);
    assert!(text.is_empty());
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

#[test]
fn harmless_enemy_opacity_is_independent_of_fading_toggle() {
    use super::entities::entity_opacity;
    let mut entity = Entity::default();
    close(entity_opacity(&entity, "Enemy", true), 1.);
    entity.is_harmless = true;
    for kind in ["Enemy", "Sniper", "Star"] {
        close(entity_opacity(&entity, kind, true), 0.3);
        close(entity_opacity(&entity, kind, false), 0.3);
    }
    close(entity_opacity(&entity, "Player", true), 1.);
    entity.alpha = 0.5;
    entity.set(Entity::FIELD_ALPHA);
    close(entity_opacity(&entity, "Enemy", true), 0.15);
    close(entity_opacity(&entity, "Enemy", false), 0.3);
}
#[test]
fn view_camera_physical_zoom_and_offset_roundtrip() {
    let viewport = world_rect(100., 50., 800., 600.);
    let cam = Camera::new([500., -200.], viewport, 1.5, 2.);
    close(cam.scale, 0.75);
    assert_eq!(cam.screen(cam.center), viewport.center());
    let point = egui::pos2(550., -100.);
    assert_eq!(cam.world(cam.screen(point)), point);
    close((cam.screen(point).x - viewport.center().x) * 2., 75.);
}
#[test]
fn view_culling_uses_only_main_viewport() {
    let cam = Camera::new([0., 0.], world_rect(0., 0., 100., 100.), 1., 1.);
    assert!(cam.visible_circle(egui::pos2(55., 0.), 5.));
    assert!(!cam.visible_circle(egui::pos2(55.01, 0.), 5.));
    assert!(!cam.visible_circle(egui::pos2(f32::NAN, 0.), 1.));
    assert_eq!(cam.world_rect(), world_rect(-50., -50., 100., 100.));
}
#[test]
fn view_uv_half_texel_crop_and_vertical_flip() {
    let crop = Rect::from_min_max(egui::pos2(0.25, 0.5), egui::pos2(0.75, 1.));
    let uv = frame_uv([10, 20, 20, 10], [100, 100], crop, false);
    close(uv.min.x, (10.5 + 19. * 0.25) / 100.);
    close(uv.min.y, 0.25);
    close(uv.max.y, 0.295);
    let flipped = frame_uv([10, 20, 20, 10], [100, 100], crop, true);
    close(flipped.min.y, 0.25);
    close(flipped.max.y, 0.205);
}
#[test]
fn view_tiles_anchor_at_world_zero_and_crop_edges() {
    let span = TileSpan::new(
        world_rect(-10., -10., 100., 100.),
        world_rect(-5., 5., 70., 60.),
    )
    .unwrap();
    assert_eq!(span.first, [-1, 0]);
    assert_eq!(span.end, [2, 2]);
    assert_eq!(span.count(), 6);
    let (dst, crop) = span.tile(-1, 0);
    assert_eq!(dst, world_rect(-5., 5., 5., 59.));
    close(crop.min.x, 59. / 64.);
    close(crop.max.x, 1.);
    close(crop.min.y, 5. / 64.);
    assert!(TileSpan::new(world_rect(0., 0., 1., 1.), world_rect(2., 2., 1., 1.)).is_none());
}
#[test]
fn view_tiles_count_is_bounded_before_emission() {
    let span = TileSpan::new(world_rect(0., 0., 1e9, 1e9), world_rect(0., 0., 1e9, 1e9)).unwrap();
    assert!(span.count() > MAX_TILE_QUADS);
    assert_eq!(
        TileSpan::new(
            world_rect(0., 0., 128., 128.),
            world_rect(0., 0., 128., 128.)
        )
        .unwrap()
        .count(),
        4
    );
}
#[test]
fn view_additive_color_preserves_premultiplied_rgb() {
    let normal = assets::rgba([255, 128, 0, 38]);
    let additive = effect_color([255, 128, 0, 38], true);
    assert_eq!(additive.a(), 0);
    assert_eq!(
        [additive.r(), additive.g(), additive.b()],
        [normal.r(), normal.g(), normal.b()]
    );
    assert!(additive.r() > 0);
}
#[test]
fn view_lightning_charge_keeps_catalog_opacity_with_effect_blending() {
    let mut cat = Catalog::load().unwrap();
    let kind = cat
        .effects
        .iter()
        .position(|v| v.name == "Lightning Charge")
        .unwrap();
    assert_eq!(cat.effects[kind].fill, [0, 225, 225, 26]);
    // Also cover an outlined aura through the same rendering path.
    cat.effects[kind].outline = true;
    cat.effects[kind].stroke = [20, 100, 200, 38];
    let mut effect = Effect::default();
    effect.effect_type = kind as i32;
    effect.radius = 40.;
    effect.set(Effect::FIELD_EFFECT_TYPE);
    effect.set(Effect::FIELD_RADIUS);
    let mut state = Entity::default();
    state.effects.push(effect);
    let mut world = World::default();
    world.entities.push(WorldEntity {
        state,
        prev: [0., 0., 15.],
        curr: [0., 0., 15.],
        since_update: 0.,
        since_radius_update: 0.,
    });
    let mut scene = Scene::default();
    scene.effect_sources.push(0);
    let ctx = egui::Context::default();
    let cam = Camera::new([0., 0.], world_rect(0., 0., 200., 200.), 1., 1.);
    for additive in [false, true] {
        let mut config = Config::default();
        config
            .game
            .insert("effect_blending".into(), additive.into());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            scene.draw_auras(
                ui.painter(),
                cam,
                &world,
                &cat,
                &config,
                Options::new(&config, &cat),
            );
        });
        output.textures_delta.clear();
        let fill = assets::rgba(cat.effects[kind].fill);
        let stroke = assets::rgba(cat.effects[kind].stroke);
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Circle(c) if c.radius == 40. && c.fill == fill)
        }));
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Circle(c) if c.radius == 40. && c.stroke.color == stroke)
        }));
    }
}

#[test]
fn view_particle_cap_overwrites_and_expires() {
    let mut scene = Scene::default();
    let p = Particle {
        pos: Pos2::ZERO,
        velocity: Vec2::ZERO,
        life: 0.5,
        total: 0.5,
        size: 2.,
        color: Color32::WHITE,
    };
    for _ in 0..MAX_PARTICLES + 20 {
        scene.add_particle(p);
    }
    assert_eq!(scene.particles.len(), MAX_PARTICLES);
    assert_eq!(scene.next_particle, 20);
    scene.update_particles(1.);
    assert!(scene.particles.is_empty());
    assert_eq!(scene.next_particle, 0);
}
#[test]
fn view_catalog_animation_settings_and_tiles() {
    let cat = Catalog::load().unwrap();
    let mut scratch = String::new();
    assert_eq!(Options::new(&Config::default(), &cat).outlines, 1);
    assert!(Options::new(&Config::default(), &cat).particles);
    zone_frame_name(
        &mut scratch,
        texture_type::NORMAL_TEXTURE,
        zone_type::SAFE_ZONE,
        2,
    );
    assert_eq!(scratch, "maps/Tiles/Dark/NormalSafe");
    assert!(cat.frames.contains_key(&scratch));
    assert!(animated_frame(&cat, &mut scratch, "entities", "torch", 0.).is_some());
    assert_eq!(
        animated_frame(&cat, &mut scratch, "entities", "torch", 0.),
        animated_frame(&cat, &mut scratch, "entities", "torch", 0.75)
    );
    assert_ne!(
        animated_frame(&cat, &mut scratch, "entities", "torch", 0.),
        animated_frame(&cat, &mut scratch, "entities", "torch", 0.125)
    );
    assert_eq!(
        animated_frame(&cat, &mut scratch, "entities", "torch", -0.125),
        animated_frame(&cat, &mut scratch, "entities", "torch", 0.625)
    );
    assert!(animated_frame(&cat, &mut scratch, "entities", "no-such-sprite", 1.).is_none());
}
#[test]
fn view_gems_respect_explicit_choice_and_win_thresholds() {
    let mut s = Entity::default();
    s.win_count = 49;
    assert_eq!(gem_tier(&s), 0);
    s.win_count = 7501;
    assert_eq!(gem_tier(&s), 7500);
    s.gem_name = "100".into();
    assert_eq!(gem_tier(&s), 100);
    s.gem_name = "invalid".into();
    assert_eq!(gem_tier(&s), 0);
}
#[test]
fn view_zone_zero_background_is_unset_and_tints_are_muted() {
    assert_eq!(
        zone_color(zone_type::SAFE_ZONE, 0),
        Color32::from_rgb(38, 74, 52)
    );
    let red = zone_color(zone_type::ACTIVE_ZONE, 0xff0000);
    assert!(red.r() < 100 && red.r() > red.g());
    assert!(red.g() > 0 && red.b() > 0);
}
#[test]
fn view_world_reset_discards_cast_watch_for_reused_ids() {
    let mut world = World::default();
    let mut scene = Scene::default();
    scene.sync_world(&world);
    scene.casts.insert(
        1,
        CastWatch {
            cooldowns: [5., 0., 0.],
            epoch: 1,
        },
    );
    world.reset();
    scene.sync_world(&world);
    assert!(scene.casts.is_empty());
    assert!(scene.particles.is_empty());
    assert_eq!(scene.world_epoch, Some(world.motion_epoch()));
}
#[test]
fn view_named_region_sprite_precedes_rectangle_fallback() {
    use crate::proto::{Area, Frame, entity_type};
    let cat = Catalog::load().unwrap();
    let mut f = Frame {
        complete: true,
        has_area: true,
        ..Frame::default()
    };
    f.area.width = 1000;
    f.area.height = 1000;
    f.area.set(Area::FIELD_WIDTH);
    f.area.set(Area::FIELD_HEIGHT);
    let mut region = Entity::default();
    region.id = 1;
    region.entity_type = entity_type::IMAGE_BACKGROUND;
    region.x = 500.;
    region.y = 500.;
    region.width = 20.;
    region.height = 20.;
    region.visual_radius = 40.;
    region.image_name = "background-objects/door_1".into();
    for n in [
        Entity::FIELD_ID,
        Entity::FIELD_ENTITY_TYPE,
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_WIDTH,
        Entity::FIELD_HEIGHT,
        Entity::FIELD_VISUAL_RADIUS,
        Entity::FIELD_IMAGE_NAME,
    ] {
        region.set(n);
    }
    f.entities.push(region);
    let mut world = World::default();
    world.apply(&mut f);
    let mut config = Config {
        show_names: false,
        ..Config::default()
    };
    config.game.insert("background_objects".into(), true.into());
    let ctx = egui::Context::default();
    let texture = ctx.load_texture(
        "region-test-atlas",
        egui::ColorImage::filled([1, 1], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    );
    let id = texture.id();
    let atlas = Atlas {
        texture: Some(texture),
        error: None,
    };
    let mut scene = Scene::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        scene.paint(
            ui.painter(),
            world_rect(0., 0., 600., 600.),
            &world,
            &cat,
            &atlas,
            &config,
            0.,
        );
    });
    output.textures_delta.clear(); // No GPU upload in this headless regression.
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Mesh(mesh) if mesh.texture_id == id)),
        "Region artwork must use its atlas sprite"
    );
    config
        .game
        .insert("background_objects".into(), false.into());
    let mut hidden = ctx.run_ui(egui::RawInput::default(), |ui| {
        scene.paint(
            ui.painter(),
            world_rect(0., 0., 600., 600.),
            &world,
            &cat,
            &atlas,
            &config,
            0.,
        );
    });
    hidden.textures_delta.clear();
    assert!(
        !hidden
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Mesh(mesh) if mesh.texture_id == id)),
        "background toggle must hide Region art"
    );
}
