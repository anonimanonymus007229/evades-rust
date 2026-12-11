use super::*;

/// Half-texel-inset atlas UVs, optionally cropped to a fractional source rect.
/// Cropping interpolates the already-inset frame, never neighbouring sprites.
pub(super) fn frame_uv(frame: [u32; 4], size: [u32; 2], crop: Rect, flip_y: bool) -> Rect {
    let [x, y, w, h] = frame;
    let lo = egui::pos2(
        (x as f32 + 0.5) / size[0].max(1) as f32,
        (y as f32 + 0.5) / size[1].max(1) as f32,
    );
    let hi = egui::pos2(
        (x as f32 + w.max(1) as f32 - 0.5) / size[0].max(1) as f32,
        (y as f32 + h.max(1) as f32 - 0.5) / size[1].max(1) as f32,
    );
    let uv = |p: Pos2| {
        egui::pos2(
            egui::lerp(lo.x..=hi.x, p.x),
            egui::lerp(lo.y..=hi.y, if flip_y { 1. - p.y } else { p.y }),
        )
    };
    Rect::from_min_max(uv(crop.min), uv(crop.max))
}

pub(super) fn visual(catalog: &Catalog, kind: i32) -> &Visual {
    use evades_sim::enemy_behavior::{LOCAL_BURNING,LOCAL_STICKY_SNIPER,LOCAL_STICKY_SHOT,LOCAL_STICKY_TRAIL};
    static LOCAL:std::sync::OnceLock<[Visual;4]>=std::sync::OnceLock::new();
    let local_index=match kind{LOCAL_BURNING=>Some(0),LOCAL_STICKY_SNIPER=>Some(1),LOCAL_STICKY_SHOT=>Some(2),LOCAL_STICKY_TRAIL=>Some(3),_=>None};
    if let Some(i)=local_index{
        return &LOCAL.get_or_init(||[(0xffa500,"Enemy"),(0x000037,"Sniper"),(0x000037,"Enemy"),(0x202045,"Enemy")].map(|(fill,kind)|Visual{kind:kind.into(),fill,stroke:0x000000,radius:18.}))[i];
    }
    usize::try_from(kind)
        .ok()
        .and_then(|i| catalog.visuals.get(i))
        .unwrap_or(&FALLBACK)
}
pub(super) fn alpha(s: &Entity) -> f32 {
    if s.has(Entity::FIELD_ALPHA) {
        finite(s.alpha, 1.).clamp(0., 1.)
    } else {
        1.
    }
}
pub(super) fn finite(n: f32, fallback: f32) -> f32 {
    if n.is_finite() { n } else { fallback }
}
pub(super) fn tint(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(finite(a, 0.).clamp(0., 1.))
}
pub(super) fn effect_color(c: [u8; 4], additive: bool) -> Color32 {
    let c = assets::rgba(c);
    if additive { c.additive() } else { c }
}
pub(super) fn world_rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}
pub(super) fn circle(p: &egui::Painter, cam: Camera, center: Pos2, radius: f32, color: Color32) {
    if radius.is_finite() && radius > 0. {
        p.circle_filled(cam.screen(center), radius * cam.scale, color);
    }
}
pub(super) fn ring(
    p: &egui::Painter,
    cam: Camera,
    center: Pos2,
    radius: f32,
    width: f32,
    color: Color32,
) {
    if radius.is_finite() && radius > 0. {
        p.circle_stroke(
            cam.screen(center),
            radius * cam.scale,
            Stroke::new(width * cam.scale, color),
        );
    }
}
pub(super) fn glow(
    p: &egui::Painter,
    cam: Camera,
    center: Pos2,
    radius: f32,
    color: Color32,
    additive: bool,
) {
    if radius <= 0. || !radius.is_finite() {
        return;
    }
    // A single triangle fan has bounded geometry and no stacked opaque discs.
    let color = if additive { color.additive() } else { color };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(cam.screen(center), color);
    for i in 0..=32 {
        mesh.colored_vertex(
            cam.screen(center + Vec2::angled(i as f32 / 32. * TAU) * radius),
            Color32::TRANSPARENT,
        );
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}
pub(super) fn text(p: &egui::Painter, center: Pos2, text: &str, color: Color32) {
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(14.),
        color,
    );
}
pub(super) fn bar(
    p: &egui::Painter,
    cam: Camera,
    rect: Rect,
    fraction: f32,
    bg: Color32,
    fg: Color32,
) {
    p.rect_filled(cam.rect(rect), 0., bg);
    let fraction = finite(fraction, 0.).clamp(0., 1.);
    if fraction > 0. {
        p.rect_filled(
            cam.rect(Rect::from_min_size(
                rect.min,
                egui::vec2(rect.width() * fraction, rect.height()),
            )),
            0.,
            fg,
        );
    }
}
pub(super) fn draw_health(
    p: &egui::Painter,
    cam: Camera,
    s: &Entity,
    center: Pos2,
    radius: f32,
    a: f32,
) {
    if !s.has(Entity::FIELD_MAX_HEALTH) || s.max_health <= 0. || !s.has(Entity::FIELD_HEALTH) {
        return;
    }
    let fraction = finite(s.health / s.max_health, 0.).clamp(0., 1.);
    let width = (radius * 2.).max(24.);
    let height = (radius * 0.16).max(3.);
    let fg = if fraction > 0.5 {
        [90, 220, 110, 255]
    } else if fraction > 0.25 {
        [240, 200, 80, 255]
    } else {
        [240, 90, 80, 255]
    };
    bar(
        p,
        cam,
        world_rect(
            center.x - width * 0.5,
            center.y - radius - height - 8.,
            width,
            height,
        ),
        fraction,
        tint(assets::rgba([16, 16, 20, 210]), a),
        tint(assets::rgba(fg), a),
    );
}
pub(super) fn draw_status(
    p: &egui::Painter,
    cam: Camera,
    s: &Entity,
    center: Pos2,
    radius: f32,
    a: f32,
    additive: bool,
    time: f32,
) {
    if radius <= 0. {
        return;
    }
    if s.is_iced {
        circle(
            p,
            cam,
            center,
            radius,
            tint(assets::color(0x96dcff), 0.32 * a),
        );
    }
    if s.is_snowballed {
        circle(
            p,
            cam,
            center,
            radius * 1.15,
            tint(assets::color(0xf0f8ff), 0.42 * a),
        );
    }
    if s.petrified {
        circle(
            p,
            cam,
            center,
            radius,
            tint(assets::color(0x827e76), 0.55 * a),
        );
    }
    if s.burning {
        let f = 0.55 + 0.45 * (time * 17. + center.x * 0.05).sin();
        glow(
            p,
            cam,
            center,
            radius * (1.5 + 0.22 * f),
            tint(assets::color(0xff8228), 0.5 * a),
            additive,
        );
    }
    let invulnerable =
        s.crumbled_invulnerability || s.shadowed_invulnerability || s.ictos_invulnerability;
    let mut radius = radius + 3.;
    let bands = [
        (s.is_iced, 0xbef0ff, 2.5),
        (s.is_snowballed, 0xe1f0ff, 2.),
        (s.petrified, 0xa09a8e, 2.5),
        (s.is_stone, 0x928c80, 2.),
        (s.is_poisoned, 0x82dc5a, 2.5),
        (s.burning, 0xff963c, 2.),
        (invulnerable, 0xffffff, 3.),
        (s.energized, 0x78d2ff, 2.),
        (s.is_bandaged, 0xf0e8d2, 2.),
        (s.provoked, 0xff5a5a, 2.),
        (s.in_fear, 0xb278ff, 2.),
        (s.shaken, 0xc8b478, 1.5),
    ];
    for (enabled, rgb, width) in bands {
        if enabled {
            let opacity = if rgb == 0xffffff {
                a * (0.75 + 0.25 * (time * 6.).sin())
            } else {
                a
            };
            ring(
                p,
                cam,
                center,
                radius,
                width,
                tint(assets::color(rgb), opacity),
            );
            radius += width + 1.;
        }
    }
}
