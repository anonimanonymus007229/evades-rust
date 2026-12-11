use super::*;

impl App {
    pub(in crate::app) fn refresh_suggestions(&mut self) {
        if self.suggest_for == self.draft {
            return;
        }
        self.suggest_for = self.draft.clone();
        self.suggest_index = 0;
        self.suggestions = chat_suggestions(
            &self.draft,
            &self.session.world,
            &self.catalog,
            self.progress.as_ref(),
            &self.servers,
        );
    }
    pub(in crate::app) fn apply_suggestion(&mut self) {
        if let Some(s) = self.suggestions.get(self.suggest_index) {
            self.draft = s.clone();
            self.chat_focus = true;
        }
    }
    pub(in crate::app) fn chat_ui(&mut self, ctx: &egui::Context) {
        if !self.config.flag("display_chat") && !self.chat_open {
            return;
        }
        self.refresh_suggestions();
        egui::Window::new("Chat")
            .default_pos([10., 390.])
            .default_width(350.)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(150.)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for message in &self.session.world.chats {
                            if !chat_visible(message, &self.config) {
                                continue;
                            }
                            let (tag, color) = chat_tag(&message.style);
                            let prefix = if !self.config.flag("hide_message_tag") && !tag.is_empty()
                            {
                                format!("[{tag}] ")
                            } else {
                                String::new()
                            };
                            let sender = if message.sender.is_empty() {
                                String::new()
                            } else {
                                format!("{}: ", message.sender)
                            };
                            ui.colored_label(color, format!("{prefix}{sender}{}", message.text));
                        }
                    });
                if self.chat_open {
                    let (tab, up, down) = ui.input_mut(|i| {
                        (
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                        )
                    });
                    if !self.suggestions.is_empty() {
                        if up {
                            self.suggest_index = (self.suggest_index + self.suggestions.len() - 1)
                                % self.suggestions.len();
                        }
                        if down {
                            self.suggest_index = (self.suggest_index + 1) % self.suggestions.len();
                        }
                        if tab {
                            self.apply_suggestion();
                        }
                    }
                    let mut output = egui::TextEdit::singleline(&mut self.draft)
                        .id(egui::Id::unique("chat-draft"))
                        .hint_text("Message or /command (Tab completes)")
                        .char_limit(200)
                        .show(ui);
                    if self.chat_focus {
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(self.draft.chars().count()),
                            )));
                        output.state.store(ctx, output.response.id);
                        output.response.request_focus();
                        self.chat_focus = false;
                    }
                    let response = output.response;
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let text = self.draft.trim().to_owned();
                        self.draft.clear();
                        self.chat_open = false;
                        self.input.release_all();
                        if !text.is_empty() {
                            self.chat_command(text);
                        }
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.chat_open = false;
                        self.input.release_all();
                    }
                    let mut clicked = None;
                    let first = self.suggest_index.saturating_sub(5);
                    for (i, s) in self.suggestions.iter().enumerate().skip(first).take(6) {
                        if ui.selectable_label(i == self.suggest_index, s).clicked() {
                            clicked = Some(i);
                        }
                    }
                    if let Some(i) = clicked {
                        self.suggest_index = i;
                        self.apply_suggestion();
                    }
                } else if ui.button("Enter / click to chat").clicked() {
                    self.chat_open = true;
                    self.chat_focus = true;
                    self.input.release_all();
                }
            });
    }
    pub(in crate::app) fn chat_command(&mut self, text: String) {
        let command = text.split_whitespace().next().unwrap_or("");
        if command.eq_ignore_ascii_case("/server") || command.eq_ignore_ascii_case("/sv") {
            let rest = text[command.len()..].trim().trim_matches('"');
            match parse_server(rest, &self.servers) {
                Some((region, index)) => {
                    self.config.region = region;
                    self.config.server = index;
                    self.preferences_dirty = true;
                    self.connect(Auth::Cached);
                }
                None => self.log("Usage: /server EU 1 (or NA / AS; /sv is an alias)"),
            }
            return;
        }
        if command.eq_ignore_ascii_case("/help") && !self.local_network {
            self.log("Commands: /warp, /surrender, /reset, /spectate, /message, /reply, /block, /unblock, /blocked, /rules, /server. Tab completes commands and arguments.");
            return;
        }
        if ["/surrender", "/forfeit", "/ff", "/disconnect", "/dc"]
            .iter()
            .any(|alias| command.eq_ignore_ascii_case(alias))
        {
            self.summary.end = RunEnd::Surrender;
        }
        let mut text = text;
        truncate_utf8(&mut text, 200);
        self.send_chat = Some(text);
    }
}

pub(in crate::app) fn parse_server(text: &str, servers: &[ServerInfo]) -> Option<(String, u32)> {
    if let Some(s) = servers.iter().find(|s| s.label.eq_ignore_ascii_case(text)) {
        return Some((s.region.as_str().to_owned(), s.backend_index));
    }
    let mut parts = text.split_whitespace();
    let region = parts.next()?.to_uppercase();
    let number = parts.next()?.parse::<u32>().ok()?;
    if !["EU", "NA", "AS"].contains(&region.as_str())
        || number == 0
        || number > 100
        || parts.next().is_some()
    {
        return None;
    }
    Some((region, number - 1))
}
pub(in crate::app) fn chat_visible(message: &proto::ChatMessage, config: &Config) -> bool {
    use proto::chat_message_style::*;
    !message.style.iter().any(|s| match *s {
        MESSAGE_STYLE_PRIVATE_MESSAGE => !config.flag("see_direct_messages"),
        MESSAGE_STYLE_REMOVED => !config.flag("see_deleted_messages"),
        _ => false,
    })
}
pub(in crate::app) fn chat_tag(styles: &[i32]) -> (&'static str, Color32) {
    use proto::chat_message_style::*;
    for s in styles {
        let tag = match *s {
            MESSAGE_STYLE_DEV => ("Dev", Color32::LIGHT_RED),
            MESSAGE_STYLE_HEAD_MOD => ("Head Mod", Color32::LIGHT_RED),
            MESSAGE_STYLE_SR_MOD => ("Sr Mod", Color32::LIGHT_GREEN),
            MESSAGE_STYLE_MOD => ("Mod", Color32::LIGHT_GREEN),
            MESSAGE_STYLE_JR_MOD => ("Jr Mod", Color32::LIGHT_GREEN),
            MESSAGE_STYLE_PRIVATE_MESSAGE => ("DM", Color32::LIGHT_BLUE),
            MESSAGE_STYLE_REMOVED => ("Deleted", Color32::GRAY),
            MESSAGE_STYLE_SERVER_IMPORTANT => ("Server", Color32::GOLD),
            MESSAGE_STYLE_SERVER_WARNING => ("Warning", Color32::LIGHT_RED),
            MESSAGE_STYLE_SERVER_INFO => ("Server", Color32::LIGHT_BLUE),
            MESSAGE_STYLE_STREAMER => ("Streamer", Color32::from_rgb(190, 140, 230)),
            MESSAGE_STYLE_YOUTUBER => ("YouTuber", Color32::LIGHT_RED),
            _ => continue,
        };
        return tag;
    }
    ("", Color32::WHITE)
}
pub(in crate::app) const CHAT_COMMANDS: &[(&str, &str, u8)] = &[
    ("warp", "", 1),
    ("surrender", "forfeit ff disconnect dc", 0),
    ("reset", "restart", 2),
    ("spectate", "spec", 3),
    ("message", "msg whisper w", 3),
    ("reply", "r", 0),
    ("block", "", 3),
    ("unblock", "", 3),
    ("blocked", "", 0),
    ("rules", "", 0),
    ("server", "sv", 4),
];
pub(in crate::app) fn quote_argument(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', ""))
    } else {
        value.to_owned()
    }
}
pub(in crate::app) fn chat_suggestions(
    draft: &str,
    world: &World,
    catalog: &Catalog,
    progress: Option<&BTreeMap<String, u32>>,
    servers: &[ServerInfo],
) -> Vec<String> {
    if draft.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(command) = draft.strip_prefix('/') {
        if let Some((name, argument)) = command.split_once(' ') {
            let Some((_, _, kind)) = CHAT_COMMANDS.iter().find(|(n, aliases, _)| {
                n.eq_ignore_ascii_case(name)
                    || aliases
                        .split_whitespace()
                        .any(|a| a.eq_ignore_ascii_case(name))
            }) else {
                return out;
            };
            let query = argument.trim_start_matches('"').to_lowercase();
            let prefix = format!("/{name} ");
            let mut add = |s: &str| {
                if s.to_lowercase().starts_with(&query) && out.len() < 64 {
                    out.push(format!("{prefix}{}", quote_argument(s)));
                }
            };
            match kind {
                1 => {
                    for (region, _) in REGIONS {
                        add(region);
                    }
                }
                2 => {
                    for (i, h) in catalog.heroes.iter().enumerate() {
                        if catalog.unlocked(i, progress) {
                            add(&h.name);
                        }
                    }
                }
                3 => {
                    for e in world.global_entities.iter().take(500) {
                        if !e.name.is_empty() {
                            add(&e.name);
                        }
                    }
                }
                4 => {
                    for s in servers {
                        add(&s.label);
                    }
                }
                _ => {}
            }
        } else {
            let query = command.to_lowercase();
            for (name, aliases, _) in CHAT_COMMANDS {
                if name.starts_with(&query)
                    || aliases.split_whitespace().any(|a| a.starts_with(&query))
                {
                    out.push(format!("/{name} "));
                }
            }
        }
    } else {
        let start = draft
            .rfind(char::is_whitespace)
            .map_or(0, |i| i + draft[i..].chars().next().unwrap().len_utf8());
        let query = draft[start..].to_lowercase();
        if !query.is_empty() {
            for e in world.global_entities.iter().take(500) {
                if !e.name.is_empty() && e.name.to_lowercase().starts_with(&query) {
                    out.push(format!("{}{}", &draft[..start], e.name));
                    if out.len() == 64 {
                        break;
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}
