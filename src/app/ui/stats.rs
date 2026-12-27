//! Compact local stats and upgrades window.
//!
//! Data is collected into `StatsEntry` rows (with a per-session
//! `SessionStatsTracker`) so multi-session clients (such as bot views) can
//! populate additional entries in `stats_entries` without changing the
//! rendering or formatting code.
use super::*;

const BG_TILE: Color32 = Color32::from_rgb(28, 28, 31);
const BG_TILE_EMPTY: Color32 = Color32::from_rgb(22, 22, 25);
const BG_TILE_MAX: Color32 = Color32::from_rgb(38, 38, 42);
const BG_BAR_TRACK: Color32 = Color32::from_rgb(44, 44, 48);
const BORDER_WINDOW: Color32 = Color32::from_rgb(54, 54, 58);
const BORDER_TILE: Color32 = Color32::from_rgb(56, 56, 62);
const BORDER_STRONG: Color32 = Color32::from_rgb(112, 112, 118);
const SEPARATOR: Color32 = Color32::from_rgb(46, 46, 50);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(232, 232, 234);
const TEXT_MUTED: Color32 = Color32::from_rgb(142, 142, 148);
const TEXT_DIM: Color32 = Color32::from_rgb(94, 94, 100);
const BAR_FILL: Color32 = Color32::from_rgb(186, 186, 192);
const BAR_FILL_MAX: Color32 = Color32::from_rgb(235, 235, 238);

const TILE_HEIGHT: f32 = 34.;
const TILE_GAP: f32 = 4.;
const DIVIDER_WIDTH: f32 = TILE_GAP * 2. + 1.;
const MIN_EXPANDED_WIDTH: f32 = 340.;

#[derive(Default)]
pub(in crate::app) struct StatsPanel {
    pub(in crate::app) open: bool,
    pub(in crate::app) show_stats: bool,
    pub(in crate::app) show_upgrades: bool,
    pub(in crate::app) tracker: SessionStatsTracker,
}

/// Tracks per-session edge-triggered counters (currently `downs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct SessionStatsTracker {
    entity_id: Option<i32>,
    was_downed: bool,
    downs: u32,
}

impl SessionStatsTracker {
    pub(in crate::app) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(in crate::app) fn observe(&mut self, world: &World) {
        let Some(own) = world.own() else {
            return;
        };
        let e = &own.state;
        let has_timer = e.has(proto::Entity::FIELD_DEATH_TIMER);
        let downed = has_timer && e.death_timer >= 0.;
        if self.entity_id != Some(e.id) {
            self.entity_id = Some(e.id);
            self.was_downed = downed;
            self.downs = u32::from(downed);
            return;
        }
        if has_timer {
            if downed && !self.was_downed {
                self.downs = self.downs.saturating_add(1);
            }
            self.was_downed = downed;
        }
    }

    pub(in crate::app) fn snapshot(&self, world: &World) -> Option<SessionStats> {
        let e = &world.own()?.state;
        let rescues = if e.has(proto::Entity::FIELD_RESCUED_COUNT) {
            e.rescued_count.max(0)
        } else {
            0
        };
        let survival = if e.has(proto::Entity::FIELD_SURVIVAL_TIME) {
            e.survival_time.max(0) as u64
        } else {
            0
        };
        Some(SessionStats {
            rescues,
            survival,
            downs: self.downs,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct SessionStats {
    pub(in crate::app) rescues: i32,
    pub(in crate::app) survival: u64,
    pub(in crate::app) downs: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct UpgradeItem {
    pub(in crate::app) label: String,
    pub(in crate::app) title: String,
    pub(in crate::app) level: i32,
    pub(in crate::app) max_level: i32,
    pub(in crate::app) is_ability: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct SessionUpgrades {
    pub(in crate::app) points: i32,
    pub(in crate::app) items: Vec<UpgradeItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct StatsEntry {
    pub(in crate::app) label: String,
    pub(in crate::app) hero_color: Option<Color32>,
    pub(in crate::app) upgrades: Option<SessionUpgrades>,
    pub(in crate::app) stats: Option<SessionStats>,
}

#[derive(serde::Deserialize)]
struct UpgradeSpec {
    increment: f32,
    max: f32,
}

#[derive(serde::Deserialize)]
struct UpgradeLimits {
    speed: UpgradeSpec,
    max_energy: UpgradeSpec,
    energy_regen: UpgradeSpec,
}

fn upgrade_limits() -> &'static UpgradeLimits {
    static LIMITS: std::sync::OnceLock<UpgradeLimits> = std::sync::OnceLock::new();
    LIMITS.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct Game {
            upgrades: UpgradeLimits,
        }
        serde_json::from_str::<Game>(include_str!("../../../data/config.json"))
            .expect("embedded upgrade limits")
            .upgrades
    })
}

fn stat_upgrade_level(current: f32, base: f32, spec: &UpgradeSpec) -> (i32, i32) {
    if spec.increment <= 0. {
        return (0, 0);
    }
    let max_level = ((spec.max - base) / spec.increment).round().max(0.) as i32;
    let level = ((current - base) / spec.increment).round().max(0.) as i32;
    (level, max_level)
}

pub(in crate::app) fn stats_compact_duration(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

pub(in crate::app) fn collect_upgrades(world: &World, config: &Config) -> Option<SessionUpgrades> {
    let e = &world.own()?.state;
    let defaults = hud_player_defaults();
    let limits = upgrade_limits();
    let speed = if e.has(proto::Entity::FIELD_SPEED) {
        e.speed
    } else {
        defaults.speed
    };
    let max_energy = if e.has(proto::Entity::FIELD_MAX_ENERGY) {
        e.max_energy as f32
    } else {
        defaults.max_energy as f32
    };
    let energy_regen = if e.has(proto::Entity::FIELD_ENERGY_REGEN) {
        e.energy_regen
    } else {
        defaults.energy_regen
    };
    let mut items = Vec::with_capacity(6);
    for (label, title, current, base, spec) in [
        ("S", "Speed", speed, defaults.speed, &limits.speed),
        (
            "E",
            "Max Energy",
            max_energy,
            defaults.max_energy as f32,
            &limits.max_energy,
        ),
        (
            "R",
            "Energy Regen",
            energy_regen,
            defaults.energy_regen,
            &limits.energy_regen,
        ),
    ] {
        let (level, max_level) = stat_upgrade_level(current, base, spec);
        items.push(UpgradeItem {
            label: label.into(),
            title: title.into(),
            level,
            max_level,
            is_ability: false,
        });
    }
    for (i, (ability, key)) in hud_abilities(e).into_iter().zip([1, 3, 2]).enumerate() {
        let Some(a) = ability else {
            continue;
        };
        let bound = hud_key_hint(config, key);
        let label = if bound.is_empty() {
            format!("A{}", i + 1)
        } else {
            bound
        };
        let title = if (a.has(proto::Ability::FIELD_NAME) && !a.name.is_empty())
            || a.has(proto::Ability::FIELD_ABILITY_TYPE)
        {
            let name = hud_ability_title(a);
            if name.is_empty() {
                format!("Ability {}", i + 1)
            } else {
                name.to_owned()
            }
        } else {
            format!("Ability {}", i + 1)
        };
        let level = if a.has(proto::Ability::FIELD_LEVEL) {
            a.level
        } else {
            0
        };
        let max_level = if a.has(proto::Ability::FIELD_MAX_LEVEL) && a.max_level > 0 {
            a.max_level
        } else {
            5
        };
        items.push(UpgradeItem {
            label,
            title,
            level,
            max_level,
            is_ability: true,
        });
    }
    let points = if e.has(proto::Entity::FIELD_UPGRADE_POINTS) {
        e.upgrade_points.max(0)
    } else {
        0
    };
    Some(SessionUpgrades { points, items })
}

pub(in crate::app) fn stats_entry(
    label: String,
    world: &World,
    config: &Config,
    catalog: &Catalog,
    tracker: &SessionStatsTracker,
) -> StatsEntry {
    let hero_color = world
        .own()
        .and_then(|own| catalog.hero(own.state.hero_type))
        .map(|h| assets::color(h.fill));
    StatsEntry {
        label,
        hero_color,
        upgrades: collect_upgrades(world, config),
        stats: tracker.snapshot(world),
    }
}

fn stats_window_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(hud_rgba(18, 18, 20, 240))
        .stroke(egui::Stroke::new(1., BORDER_WINDOW))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 8))
}

fn stats_style(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(TEXT_PRIMARY);
    v.widgets.inactive.bg_fill = Color32::from_rgb(28, 28, 30);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(28, 28, 30);
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1., BORDER_TILE);
    v.widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 42);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 38, 42);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1., BORDER_STRONG);
    v.widgets.active.bg_fill = Color32::from_rgb(46, 46, 50);
    v.widgets.active.bg_stroke = egui::Stroke::new(1., Color32::from_rgb(160, 160, 166));
    v.selection.bg_fill = Color32::from_rgb(60, 60, 64);
    v.selection.stroke = egui::Stroke::new(1., Color32::from_rgb(210, 210, 214));
}

fn measure_text(ui: &egui::Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, TEXT_PRIMARY)
        .size()
        .x
}

fn tile_min_width(ui: &egui::Ui, item: &UpgradeItem) -> f32 {
    let label_w = measure_text(ui, &item.label, FontId::proportional(10.));
    let value_w = measure_text(ui, &item.level.to_string(), FontId::proportional(12.5));
    label_w.max(value_w).max(16.) + 10.
}

fn points_badge_width(ui: &egui::Ui, points: i32) -> f32 {
    measure_text(ui, &format!("+{points}"), FontId::proportional(11.)) + 10.
}

fn draw_upgrade_tile(ui: &mut egui::Ui, item: &UpgradeItem, width: f32) {
    let maxed = item.max_level > 0 && item.level >= item.max_level;
    let label_font = FontId::proportional(10.);
    let value_font = FontId::proportional(12.5);
    let label_color = if maxed { TEXT_PRIMARY } else { TEXT_MUTED };
    let value_color = if maxed || item.level > 0 {
        TEXT_PRIMARY
    } else {
        TEXT_DIM
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, TILE_HEIGHT), egui::Sense::hover());
    let bg = if maxed {
        BG_TILE_MAX
    } else if item.level > 0 {
        BG_TILE
    } else {
        BG_TILE_EMPTY
    };
    let border = if response.hovered() || maxed {
        BORDER_STRONG
    } else {
        BORDER_TILE
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        4.,
        bg,
        egui::Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(rect.center().x, rect.top() + 3.),
        Align2::CENTER_TOP,
        &item.label,
        label_font,
        label_color,
    );
    painter.text(
        egui::pos2(rect.center().x, rect.top() + 14.5),
        Align2::CENTER_TOP,
        item.level.to_string(),
        value_font,
        value_color,
    );
    let bar_h = 2.5;
    let bar = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 3., rect.bottom() - bar_h - 2.5),
        egui::pos2(rect.right() - 3., rect.bottom() - 2.5),
    );
    painter.rect_filled(bar, 1., BG_BAR_TRACK);
    let frac = if item.max_level > 0 {
        (item.level as f32 / item.max_level as f32).clamp(0., 1.)
    } else {
        0.
    };
    if frac > 0. {
        let filled = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * frac, bar_h));
        painter.rect_filled(filled, 1., if maxed { BAR_FILL_MAX } else { BAR_FILL });
    }
    response.on_hover_text(format!(
        "{} · {}/{}",
        item.title, item.level, item.max_level
    ));
}

fn draw_points_badge(ui: &mut egui::Ui, points: i32, width: f32) {
    let text = format!("+{points}");
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, TILE_HEIGHT), egui::Sense::hover());
    ui.painter().rect(
        rect,
        4.,
        BG_TILE_MAX,
        egui::Stroke::new(1., BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.),
        TEXT_PRIMARY,
    );
    response.on_hover_text(format!(
        "{points} unspent upgrade point{}",
        if points == 1 { "" } else { "s" }
    ));
}

fn draw_upgrade_row(ui: &mut egui::Ui, upgrades: &SessionUpgrades) {
    let avail = ui.available_width().max(0.);
    let count = upgrades.items.len();
    let has_divider =
        upgrades.items.iter().any(|i| !i.is_ability) && upgrades.items.iter().any(|i| i.is_ability);
    let points_w = (upgrades.points > 0).then(|| points_badge_width(ui, upgrades.points));
    let min_widths: Vec<f32> = upgrades
        .items
        .iter()
        .map(|item| tile_min_width(ui, item))
        .collect();
    let gap_count = count.saturating_sub(1 + usize::from(has_divider));
    let gaps_w = TILE_GAP * gap_count as f32
        + if has_divider { DIVIDER_WIDTH } else { 0. }
        + points_w.map_or(0., |w| TILE_GAP + w);
    let min_total = min_widths.iter().sum::<f32>() + gaps_w;
    let extra = (avail - min_total).max(0.);
    let per_tile_extra = if count > 0 { extra / count as f32 } else { 0. };

    let mut saw_ability = false;
    for (i, (item, min_w)) in upgrades.items.iter().zip(min_widths).enumerate() {
        if item.is_ability && !saw_ability {
            saw_ability = true;
            if i > 0 {
                let (div, _) = ui.allocate_exact_size(
                    egui::vec2(DIVIDER_WIDTH, TILE_HEIGHT),
                    egui::Sense::hover(),
                );
                ui.painter().vline(
                    div.center().x,
                    egui::Rangef::new(div.top() + 5., div.bottom() - 5.),
                    egui::Stroke::new(1., SEPARATOR),
                );
            }
        } else if i > 0 {
            ui.add_space(TILE_GAP);
        }
        draw_upgrade_tile(ui, item, min_w + per_tile_extra);
    }
    if let Some(w) = points_w {
        ui.add_space(TILE_GAP);
        draw_points_badge(ui, upgrades.points, w);
    }
}

fn draw_stats_line(ui: &mut egui::Ui, stats: &SessionStats) {
    let font = FontId::proportional(11.5);
    let items = [
        ("Rescues", stats.rescues.to_string()),
        ("Survival", stats_compact_duration(stats.survival)),
        ("Downs", stats.downs.to_string()),
    ];
    let width = ui.available_width().max(0.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 18.), egui::Sense::hover());
    let painter = ui.painter();
    let label_widths: Vec<f32> = items
        .iter()
        .map(|(k, _)| measure_text(ui, k, font.clone()))
        .collect();
    let val_widths: Vec<f32> = items
        .iter()
        .map(|(_, v)| measure_text(ui, v, font.clone()))
        .collect();
    let pair_gap = 4.;
    let totals: Vec<f32> = label_widths
        .iter()
        .zip(&val_widths)
        .map(|(l, v)| l + pair_gap + v)
        .collect();
    let positions = [
        rect.left(),
        rect.center().x - totals[1] * 0.5,
        rect.right() - totals[2],
    ];
    for (i, ((label, value), x)) in items.iter().zip(positions).enumerate() {
        painter.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            TEXT_MUTED,
        );
        painter.text(
            egui::pos2(x + label_widths[i] + pair_gap, rect.center().y),
            Align2::LEFT_CENTER,
            value,
            font.clone(),
            TEXT_PRIMARY,
        );
    }
}

fn draw_separator(ui: &mut egui::Ui) {
    ui.add_space(5.);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0., SEPARATOR);
    ui.add_space(5.);
}

fn draw_hero_label(
    ui: &mut egui::Ui,
    entry: &StatsEntry,
    name_col_w: f32,
    name_font: &FontId,
    height: f32,
) {
    let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(10., height), egui::Sense::hover());
    let dot_color = entry.hero_color.unwrap_or(TEXT_MUTED);
    ui.painter().circle_filled(dot_rect.center(), 4., dot_color);
    ui.painter().circle_stroke(
        dot_rect.center(),
        4.,
        egui::Stroke::new(1., Color32::from_black_alpha(160)),
    );
    ui.add_space(5.);
    let (name_rect, _) =
        ui.allocate_exact_size(egui::vec2(name_col_w, height), egui::Sense::hover());
    ui.painter().text(
        egui::pos2(name_rect.left(), name_rect.center().y),
        Align2::LEFT_CENTER,
        &entry.label,
        name_font.clone(),
        TEXT_PRIMARY,
    );
}

fn draw_session_block(
    ui: &mut egui::Ui,
    entry: &StatsEntry,
    name_col_w: f32,
    name_font: &FontId,
    show_stats: bool,
    show_upgrades: bool,
) {
    if show_upgrades {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            draw_hero_label(ui, entry, name_col_w, name_font, TILE_HEIGHT);
            ui.add_space(8.);
            if let Some(upgrades) = &entry.upgrades {
                draw_upgrade_row(ui, upgrades);
            } else {
                let (wait_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width().max(0.), TILE_HEIGHT),
                    egui::Sense::hover(),
                );
                ui.painter().text(
                    egui::pos2(wait_rect.left(), wait_rect.center().y),
                    Align2::LEFT_CENTER,
                    "Waiting…",
                    name_font.clone(),
                    TEXT_MUTED,
                );
            }
        });
        if show_stats {
            ui.add_space(4.);
            if let Some(stats) = &entry.stats {
                draw_stats_line(ui, stats);
            }
        }
    } else if show_stats {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            draw_hero_label(ui, entry, name_col_w, name_font, 18.);
            ui.add_space(8.);
            if let Some(stats) = &entry.stats {
                draw_stats_line(ui, stats);
            } else {
                let (wait_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width().max(0.), 18.),
                    egui::Sense::hover(),
                );
                ui.painter().text(
                    egui::pos2(wait_rect.left(), wait_rect.center().y),
                    Align2::LEFT_CENTER,
                    "Waiting…",
                    name_font.clone(),
                    TEXT_MUTED,
                );
            }
        });
    }
}

fn draw_sessions(ui: &mut egui::Ui, entries: &[StatsEntry], show_stats: bool, show_upgrades: bool) {
    if entries.is_empty() {
        ui.colored_label(TEXT_MUTED, "No active sessions");
        return;
    }
    let name_font = FontId::proportional(12.);
    let name_col_w = entries
        .iter()
        .map(|e| measure_text(ui, &e.label, name_font.clone()))
        .fold(0., f32::max);
    for (i, entry) in entries.iter().enumerate() {
        if i > 0 {
            draw_separator(ui);
        }
        draw_session_block(ui, entry, name_col_w, &name_font, show_stats, show_upgrades);
    }
}

impl App {
    fn stats_session_label(&self) -> String {
        if let Some(own) = self.session.world.own()
            && !own.state.name.is_empty()
        {
            return own.state.name.clone();
        }
        if !self.account_name.is_empty() {
            return self.account_name.clone();
        }
        "Local".into()
    }

    /// Collects rows for the Stats window. Multi-session editions can append
    /// additional `stats_entry(label, &session.world, &self.config, &self.catalog, &session.stats_tracker)` rows here.
    fn stats_entries(&self) -> Vec<StatsEntry> {
        vec![stats_entry(
            self.stats_session_label(),
            &self.session.world,
            &self.config,
            &self.catalog,
            &self.stats.tracker,
        )]
    }

    pub(in crate::app) fn stats_ui(&mut self, ctx: &egui::Context, canvas: egui::Rect) {
        let mut open = self.stats.open;
        let expanded = self.stats.show_stats || self.stats.show_upgrades;
        let entries = if expanded {
            self.stats_entries()
        } else {
            Vec::new()
        };
        egui::Window::new(
            RichText::new("Stats")
                .size(13.)
                .strong()
                .color(TEXT_PRIMARY),
        )
        .id(egui::Id::unique("stats-window"))
        .open(&mut open)
        .resizable(false)
        .frame(stats_window_frame())
        .default_pos([(canvas.right() - 360.).max(10.), 58.])
        .show(ctx, |ui| {
            stats_style(ui);
            if expanded {
                ui.set_min_width(MIN_EXPANDED_WIDTH);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                ui.checkbox(
                    &mut self.stats.show_stats,
                    RichText::new("Show stats").size(12.5),
                );
                ui.checkbox(
                    &mut self.stats.show_upgrades,
                    RichText::new("Show upgrades").size(12.5),
                );
            });
            if expanded {
                draw_separator(ui);
                draw_sessions(
                    ui,
                    &entries,
                    self.stats.show_stats,
                    self.stats.show_upgrades,
                );
            }
        });
        self.stats.open = open;
    }
}
