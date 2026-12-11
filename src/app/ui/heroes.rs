use super::*;

impl App {
    pub(in crate::app) fn heroes_ui(&mut self, ui: &mut egui::Ui) {
        let canvas = ui.max_rect();
        let scale = (0.6 + 0.4 * self.config.number("interface_scale")).clamp(0.25, 3.)
            / ui.ctx().pixels_per_point();
        let p = HeroCanvas {
            painter: ui.painter().with_clip_rect(canvas),
            origin: canvas.min,
            scale,
            font: assets::reference_font(ui.ctx()),
        };
        let sw = canvas.width() / scale;
        let sh = canvas.height() / scale;
        let mut order: Vec<usize> = (0..self.catalog.heroes.len())
            .filter(|&i| !self.catalog.heroes[i].name.is_empty())
            .collect();
        order.sort_by_key(|&i| (self.catalog.heroes[i].order, i));
        let columns = hero_columns(sw);
        let state_id = egui::Id::unique("hero-cpp-menu-state");
        let (mut cursor, mut server_open) = ui
            .ctx()
            .data_mut(|data| data.get_temp::<(usize, bool)>(state_id).unwrap_or_default());
        cursor = cursor.min(order.len().saturating_sub(1));
        let interactive = !self.settings_open && !self.console_open;
        let mut chosen = None;
        let mut switch = None;
        let mut back = false;
        let mut logout = false;
        let bx = sw - 174.;
        let back_rect = p.hero_rect(24., 30., 70., 26.);
        let logout_rect = p.hero_rect(104., 30., 90., 26.);
        let button_rect = p.hero_rect(bx, 30., 150., 26.);
        let keyboard = !ui.ctx().egui_wants_keyboard_input();
        if interactive {
            ui.input(|input| {
                // SDL dispatches the buffered events chronologically. A successful
                // activation transfers ownership out of HeroSelect immediately.
                for event in &input.events {
                    match event {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } if keyboard && !order.is_empty() => {
                            cursor = hero_cursor(cursor, columns, order.len(), *key);
                            if matches!(key, egui::Key::Enter | egui::Key::Space)
                                && !(*key == egui::Key::Enter && modifiers.alt)
                                && self.hero_unlocked(order[cursor])
                            {
                                chosen = Some(order[cursor]);
                                break;
                            }
                        }
                        egui::Event::PointerButton {
                            pos, pressed: true, ..
                        } => {
                            if server_open {
                                switch = self.servers.iter().enumerate().find_map(|(i, server)| {
                                    (p.hero_rect(bx, 58. + i as f32 * 24., 150., 24.)
                                        .contains(*pos)
                                        && server.label != self.selected_server_label)
                                        .then_some(i)
                                });
                                server_open = false;
                                if switch.is_some() {
                                    break;
                                }
                            } else if back_rect.contains(*pos) {
                                back = true;
                                break;
                            } else if logout_rect.contains(*pos) {
                                logout = true;
                                break;
                            } else if button_rect.contains(*pos) {
                                server_open = !self.servers.is_empty();
                            } else {
                                chosen = order.iter().enumerate().find_map(|(slot, &index)| {
                                    (p.hero_screen_rect(hero_cell(sw, slot)).contains(*pos)
                                        && self.hero_unlocked(index))
                                    .then_some(index)
                                });
                                if chosen.is_some() {
                                    break;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            });
        }
        p.hero_fill(0., 0., sw, sh, HERO_BG);
        p.hero_text("Choose your hero", sw * 0.5, 48., true, HERO_TEXT);
        let subtitle = if self.account_name.is_empty() {
            "click a hero, or arrow keys + Enter".to_owned()
        } else {
            format!(
                "{}  -  click a hero, or arrow keys + Enter",
                self.account_name
            )
        };
        p.hero_text(&subtitle, sw * 0.5, 72., true, HERO_TEXT_DIM);
        let notice = if self.progress.is_none() {
            Some("no account progress loaded - showing all heroes")
        } else if self.guest {
            Some("guest account - register at evades.io to unlock heroes")
        } else {
            None
        };
        if let Some(notice) = notice {
            p.hero_text(notice, sw * 0.5, 96., true, HERO_TEXT_DIM);
        }
        // An open picker owns every pointer click, even outside its bounds.
        let hovered = if interactive && !server_open {
            ui.input(|input| input.pointer.hover_pos()).and_then(|pos| {
                (0..order.len()).find(|&slot| p.hero_screen_rect(hero_cell(sw, slot)).contains(pos))
            })
        } else {
            None
        };
        let active = hovered.unwrap_or(cursor);
        for (slot, &index) in order.iter().enumerate() {
            let cell = hero_cell(sw, slot);
            let hero = &self.catalog.heroes[index];
            let open = self.hero_unlocked(index);
            let selected = slot == active;
            let (body, border, back) = hero_colors(hero.fill, open);
            p.hero_fill(cell.left(), cell.top(), 158., 108., back);
            p.hero_stroke(
                cell,
                if selected { 2. } else { 1. },
                if selected { HERO_SELECTED } else { border },
            );
            let cx = cell.center().x;
            let cy = cell.top() + 36.;
            if open {
                p.hero_circle(cx, cy, 25., hero_alpha(body, 0.16));
            }
            p.hero_circle(cx, cy, 19., body);
            p.hero_text(
                &hero.name,
                cx,
                cell.top() + 58.,
                true,
                if open { HERO_TEXT } else { HERO_TEXT_DIM },
            );
            for (ability, dx) in hero.abilities[..2].iter().zip([-52., 24.]) {
                if ability.is_empty() {
                    continue;
                }
                let icon = format!("abilities/{}", ability.to_lowercase().replace(' ', "_"));
                self.atlas.paint(
                    &p.painter,
                    &self.catalog,
                    &icon,
                    p.hero_rect(cx + dx, cy - 14., 28., 28.),
                    Color32::from_white_alpha(if open { 255 } else { 80 }),
                );
            }
            if open {
                let abilities = hero.abilities[..2]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(" / ");
                let text = hero_ellipsize(&abilities, 144., |s| p.hero_width(s));
                p.hero_text(&text, cx, cell.top() + 78., true, HERO_TEXT_DIM);
            } else {
                let requirement = self
                    .catalog
                    .unlocks
                    .get(index)
                    .map(|rule| rule.hint.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("locked");
                let lines = hero_requirement_lines(requirement, |s| p.hero_width(s));
                for (line, text) in lines.iter().enumerate() {
                    p.hero_text(
                        text,
                        cx,
                        cell.top() + 72. + line as f32 * HERO_LINE_HEIGHT,
                        true,
                        HERO_TEXT_DIM,
                    );
                }
            }
            if interactive && !server_open && open {
                let response = ui.interact(
                    p.hero_screen_rect(cell),
                    egui::Id::unique(("hero-cpp-card", index)),
                    egui::Sense::hover(),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        }
        let back_hot = interactive && ui.rect_contains_pointer(back_rect);
        p.hero_fill(
            24.,
            30.,
            70.,
            26.,
            if back_hot {
                Color32::from_rgb(38, 38, 38)
            } else {
                HERO_PANEL
            },
        );
        p.hero_stroke(
            egui::Rect::from_min_size(egui::pos2(24., 30.), egui::vec2(70., 26.)),
            1.,
            if back_hot { HERO_LINE_HOT } else { HERO_LINE },
        );
        p.hero_text(
            "Back",
            59.,
            33.,
            true,
            if back_hot { HERO_TEXT } else { HERO_TEXT_DIM },
        );
        let logout_hot = interactive && ui.rect_contains_pointer(logout_rect);
        p.hero_fill(
            104.,
            30.,
            90.,
            26.,
            if logout_hot {
                Color32::from_rgb(52, 34, 36)
            } else {
                HERO_PANEL
            },
        );
        p.hero_stroke(
            egui::Rect::from_min_size(egui::pos2(104., 30.), egui::vec2(90., 26.)),
            1.,
            if logout_hot {
                Color32::from_rgb(120, 78, 82)
            } else {
                HERO_LINE
            },
        );
        p.hero_text(
            "Log out",
            149.,
            33.,
            true,
            if logout_hot {
                Color32::from_rgb(226, 160, 162)
            } else {
                HERO_TEXT_DIM
            },
        );
        let server_hot = interactive && ui.rect_contains_pointer(button_rect);
        p.hero_fill(
            bx,
            30.,
            150.,
            26.,
            if server_hot {
                Color32::from_rgb(38, 38, 38)
            } else {
                HERO_PANEL
            },
        );
        p.hero_stroke(
            egui::Rect::from_min_size(egui::pos2(bx, 30.), egui::vec2(150., 26.)),
            1.,
            if server_hot { HERO_LINE_HOT } else { HERO_LINE },
        );

        p.hero_text(
            if self.selected_server_label.is_empty() {
                "server"
            } else {
                &self.selected_server_label
            },
            bx + 10.,
            33.,
            false,
            if server_hot { HERO_TEXT } else { HERO_TEXT_DIM },
        );
        let ax = bx + 134.;
        let ay = 43. + if server_open { 2. } else { -2. };
        let dir = if server_open { -1. } else { 1. };
        p.hero_line([ax - 5., ay], [ax, ay + 5. * dir], 1.6, HERO_TEXT_DIM);
        p.hero_line([ax, ay + 5. * dir], [ax + 5., ay], 1.6, HERO_TEXT_DIM);
        if interactive && (back_hot || logout_hot || server_hot) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if server_open {
            for (i, server) in self.servers.iter().enumerate() {
                let y = 58. + i as f32 * 24.;
                let rect = p.hero_rect(bx, y, 150., 24.);
                let hot = interactive && ui.rect_contains_pointer(rect);
                p.hero_fill(
                    bx,
                    y,
                    150.,
                    24.,
                    if hot {
                        Color32::from_rgb(38, 38, 38)
                    } else {
                        HERO_PANEL
                    },
                );
                p.hero_stroke(
                    egui::Rect::from_min_size(egui::pos2(bx, y), egui::vec2(150., 24.)),
                    1.,
                    HERO_LINE,
                );
                p.hero_text(
                    &format!("{} ({})", server.label, server.connected),
                    bx + 10.,
                    y + 2.,
                    false,
                    if server.label == self.selected_server_label || hot {
                        HERO_TEXT
                    } else {
                        HERO_TEXT_DIM
                    },
                );
                if hot {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            if self.servers.is_empty() {
                p.hero_text("no server list yet", bx + 10., 62., false, HERO_TEXT_DIM);
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(state_id, (cursor, server_open)));
        if back {
            ui.ctx()
                .data_mut(|data| data.insert_temp(state_id, (cursor, false)));
            self.hero_back_to_login();
        } else if logout {
            self.logout();
        } else if let Some(index) = switch {
            self.config.region = self.servers[index].region.as_str().to_owned();
            self.config.server = self.servers[index].backend_index;
            self.preferences_dirty = true;
            self.connect(Auth::Cached);
        } else if let Some(index) = chosen {
            self.config.hero = index as i32;
            self.preferences_dirty = true;
            self.begin_play();
        }
    }

    fn hero_back_to_login(&mut self) {
        // Returning to the menu is not logout: preserve account/cache and any
        // entered credentials, but cancel pending joins and automatic reconnect.
        self.restore_pending_auth();
        self.resume_play = false;
        self.browser_discard = true;
        self.close_transport();
        self.phase = Phase::Login;
        self.status = "Returned to login menu".into();
    }
}

pub(in crate::app) const HERO_LINE_HEIGHT: f32 = 20.;
pub(in crate::app) const HERO_TEXT: Color32 = Color32::from_rgb(235, 235, 235);
pub(in crate::app) const HERO_TEXT_DIM: Color32 = Color32::from_rgb(140, 140, 140);
pub(in crate::app) const HERO_BG: Color32 = Color32::from_rgb(18, 18, 18);
pub(in crate::app) const HERO_PANEL: Color32 = Color32::from_rgb(24, 24, 24);
pub(in crate::app) const HERO_LINE: Color32 = Color32::from_rgb(42, 42, 42);
pub(in crate::app) const HERO_LINE_HOT: Color32 = Color32::from_rgb(110, 110, 110);
pub(in crate::app) const HERO_SELECTED: Color32 = Color32::from_rgb(200, 200, 200);
pub(in crate::app) struct HeroCanvas {
    pub(in crate::app) painter: egui::Painter,
    pub(in crate::app) origin: egui::Pos2,
    pub(in crate::app) scale: f32,
    pub(in crate::app) font: egui::FontId,
}
impl HeroCanvas {
    pub(in crate::app) fn hero_rect(&self, x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
        self.hero_screen_rect(egui::Rect::from_min_size(
            egui::pos2(x, y),
            egui::vec2(w, h),
        ))
    }
    pub(in crate::app) fn hero_screen_rect(&self, rect: egui::Rect) -> egui::Rect {
        egui::Rect::from_min_max(
            self.origin + rect.min.to_vec2() * self.scale,
            self.origin + rect.max.to_vec2() * self.scale,
        )
    }
    pub(in crate::app) fn hero_fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        assets::reference_rect(&self.painter, self.hero_rect(x, y, w, h), color);
    }
    pub(in crate::app) fn hero_stroke(&self, rect: egui::Rect, thickness: f32, color: Color32) {
        // SDL's frame is made of four inset rectangles, not a centered stroke.
        let (x, y, w, h) = (rect.left(), rect.top(), rect.width(), rect.height());
        self.hero_fill(x, y, w, thickness, color);
        self.hero_fill(x, y + h - thickness, w, thickness, color);
        self.hero_fill(x, y + thickness, thickness, h - thickness * 2., color);
        self.hero_fill(
            x + w - thickness,
            y + thickness,
            thickness,
            h - thickness * 2.,
            color,
        );
    }
    pub(in crate::app) fn hero_circle(&self, x: f32, y: f32, radius: f32, color: Color32) {
        assets::reference_circle(
            &self.painter,
            self.origin + egui::vec2(x, y) * self.scale,
            radius * self.scale,
            color,
            None,
        );
    }
    pub(in crate::app) fn hero_line(
        &self,
        a: [f32; 2],
        b: [f32; 2],
        thickness: f32,
        color: Color32,
    ) {
        self.painter.line_segment(
            [
                self.origin + egui::vec2(a[0], a[1]) * self.scale,
                self.origin + egui::vec2(b[0], b[1]) * self.scale,
            ],
            egui::Stroke::new(thickness * self.scale, color),
        );
    }
    pub(in crate::app) fn hero_font(&self) -> egui::FontId {
        egui::FontId::new(self.font.size * self.scale, self.font.family.clone())
    }
    pub(in crate::app) fn hero_width(&self, text: &str) -> f32 {
        self.painter
            .layout_no_wrap(text.to_owned(), self.hero_font(), HERO_TEXT)
            .size()
            .x
            / self.scale
    }
    pub(in crate::app) fn hero_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        centered: bool,
        color: Color32,
    ) {
        self.painter.text(
            self.origin + egui::vec2(x, y) * self.scale,
            if centered {
                Align2::CENTER_TOP
            } else {
                Align2::LEFT_TOP
            },
            text,
            self.hero_font(),
            color,
        );
    }
}
pub(in crate::app) fn hero_columns(width: f32) -> usize {
    (((width - 100.) / 170.) as usize).max(1)
}
pub(in crate::app) fn hero_cell(width: f32, slot: usize) -> egui::Rect {
    let columns = hero_columns(width);
    let grid_width = columns as f32 * 170. - 12.;
    egui::Rect::from_min_size(
        egui::pos2(
            (width - grid_width) * 0.5 + (slot % columns) as f32 * 170.,
            132. + (slot / columns) as f32 * 120.,
        ),
        egui::vec2(158., 108.),
    )
}
pub(in crate::app) fn hero_cursor(
    cursor: usize,
    columns: usize,
    count: usize,
    key: egui::Key,
) -> usize {
    if count == 0 {
        return 0;
    }
    match key {
        egui::Key::ArrowLeft => (cursor + count - 1) % count,
        egui::Key::ArrowRight => (cursor + 1) % count,
        egui::Key::ArrowUp => cursor.saturating_sub(columns),
        egui::Key::ArrowDown => (cursor + columns).min(count - 1),
        _ => cursor,
    }
}
pub(in crate::app) fn hero_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.) as u8)
}
pub(in crate::app) fn hero_colors(fill: u32, unlocked: bool) -> (Color32, Color32, Color32) {
    if !unlocked {
        return (
            Color32::from_rgb(60, 60, 60),
            Color32::from_rgb(34, 34, 34),
            Color32::from_rgb(20, 20, 20),
        );
    }
    // The hero hue survives only as a faint tint over the neutral panel, so the
    // grid keeps the dark palette without every card shouting its own color.
    let channel = |shift: u32| ((fill >> shift) & 255u32) as f32;
    let tint = |shift: u32, base: u8, amount: f32| {
        (channel(shift) * amount + base as f32 * (1. - amount)) as u8
    };
    (
        assets::color(fill),
        Color32::from_rgb(
            tint(16, HERO_LINE.r(), 0.12),
            tint(8, HERO_LINE.g(), 0.12),
            tint(0, HERO_LINE.b(), 0.12),
        ),
        Color32::from_rgb(
            tint(16, HERO_PANEL.r(), 0.06),
            tint(8, HERO_PANEL.g(), 0.06),
            tint(0, HERO_PANEL.b(), 0.06),
        ),
    )
}
pub(in crate::app) fn hero_ellipsize(
    text: &str,
    width: f32,
    measure: impl Fn(&str) -> f32,
) -> String {
    if measure(text) <= width {
        return text.to_owned();
    }
    let room = width - measure("...");
    if room <= 0. {
        return "...".to_owned();
    }
    let mut end = 0;
    for (index, ch) in text.char_indices() {
        let next = index + ch.len_utf8();
        if measure(&text[..next]) > room {
            break;
        }
        end = next;
    }
    format!("{}...", &text[..end])
}
pub(in crate::app) fn hero_requirement_lines(
    text: &str,
    measure: impl Fn(&str) -> f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        if lines.len() == 2 {
            break;
        }
        let probe = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && measure(&probe) > 148. {
            lines.push(line);
            line = word.to_owned();
        } else {
            line = probe;
        }
    }
    if !line.is_empty() && lines.len() < 2 {
        lines.push(line);
    }
    if let Some(last) = lines.last_mut() {
        *last = hero_ellipsize(last, 148., measure);
    }
    lines
}
pub(in crate::app) fn paint_hero_token(
    painter: &egui::Painter,
    rect: egui::Rect,
    hero: &assets::Hero,
) {
    let radius = rect.width().min(rect.height()) * 0.45;
    painter.circle_filled(rect.center(), radius, assets::color(hero.fill));
    painter.circle_stroke(
        rect.center(),
        radius,
        egui::Stroke::new(1.5, assets::color(hero.stroke)),
    );
}
