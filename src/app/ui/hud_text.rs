use super::*;

pub(in crate::app) const HUD_STAT_TAGS: [&str; 6] = [
    "(+spd)", "(-spd)", "(spd)", "(+regen)", "(-regen)", "(regen)",
];
pub(in crate::app) fn hud_value_char(c: u8) -> bool {
    c.is_ascii_digit() || matches!(c, b'.' | b'%' | b'/')
}
pub(in crate::app) fn hud_value_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut end = start;
    while end < bytes.len() && hud_value_char(bytes[end]) {
        end += 1;
    }
    while end > start && matches!(bytes[end - 1], b'.' | b'/') {
        end -= 1;
    }
    end
}
pub(in crate::app) fn hud_tokenize(line: &str, level: i32) -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < line.len() {
        let tag = HUD_STAT_TAGS
            .iter()
            .find(|tag| line[i..].starts_with(**tag));
        if tag.is_some() || line.as_bytes()[i].is_ascii_digit() {
            if !plain.is_empty() {
                out.push((std::mem::take(&mut plain), HUD_TEXT));
            }
            if let Some(tag) = tag {
                out.push(((*tag).into(), Color32::from_rgb(132, 200, 148)));
                i += tag.len();
            } else {
                let end = hud_value_end(line, i);
                let run = &line[i..end];
                let parts: Vec<_> = run.split('/').collect();
                if parts.len() >= 2 {
                    for (k, part) in parts.iter().enumerate() {
                        if k > 0 {
                            out.push(("/".into(), HUD_DIM));
                        }
                        out.push((
                            (*part).into(),
                            if level > 0 && k + 1 == level as usize {
                                Color32::from_rgb(255, 214, 120)
                            } else {
                                Color32::from_rgb(104, 156, 206)
                            },
                        ));
                    }
                } else {
                    out.push((run.into(), Color32::from_rgb(120, 200, 255)));
                }
                i = end;
            }
        } else {
            let c = line[i..].chars().next().expect("remaining character");
            plain.push(c);
            i += c.len_utf8();
        }
    }
    if !plain.is_empty() {
        out.push((plain, HUD_TEXT));
    }
    out
}
// Literal port of render/ability_text.cpp. These HUD annotations intentionally
// do not change the shared hero-menu description formatter.
pub(in crate::app) fn hud_ends_sentence(t: &[u8], i: usize) -> bool {
    t[i] == b'.'
        && !(i > 0 && t[i - 1].is_ascii_digit() && i + 1 < t.len() && t[i + 1].is_ascii_digit())
}
pub(in crate::app) fn hud_words_around(
    text: &str,
    begin: usize,
    end: usize,
    count: usize,
) -> (Vec<String>, Vec<String>) {
    let t = text.as_bytes();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut i = begin;
    while i > 0 && before.len() < count {
        while i > 0 && !t[i - 1].is_ascii_alphabetic() {
            if hud_ends_sentence(t, i - 1) {
                return (before, hud_words_after(text, end, count));
            }
            i -= 1;
        }
        let stop = i;
        while i > 0 && t[i - 1].is_ascii_alphabetic() {
            i -= 1;
        }
        if i == stop {
            break;
        }
        before.push(text[i..stop].to_ascii_lowercase());
    }
    after.extend(hud_words_after(text, end, count));
    (before, after)
}
pub(in crate::app) fn hud_words_after(text: &str, end: usize, count: usize) -> Vec<String> {
    let t = text.as_bytes();
    let mut out = Vec::new();
    let mut j = end;
    while j < t.len() && out.len() < count {
        while j < t.len() && !t[j].is_ascii_alphabetic() {
            if hud_ends_sentence(t, j) {
                return out;
            }
            j += 1;
        }
        let start = j;
        while j < t.len() && t[j].is_ascii_alphabetic() {
            j += 1;
        }
        if j == start {
            break;
        }
        out.push(text[start..j].to_ascii_lowercase());
    }
    out
}
pub(in crate::app) fn hud_says_less(word: &str) -> bool {
    matches!(
        word,
        "decrease"
            | "decreases"
            | "reduce"
            | "reduces"
            | "reducing"
            | "reduced"
            | "slow"
            | "slows"
            | "slower"
            | "lose"
            | "loses"
            | "lower"
            | "drain"
            | "drains"
            | "below"
            | "less"
    )
}
pub(in crate::app) fn hud_says_more(word: &str) -> bool {
    matches!(
        word,
        "gain"
            | "gains"
            | "grant"
            | "grants"
            | "boost"
            | "boosts"
            | "increase"
            | "increases"
            | "restore"
            | "recover"
            | "faster"
            | "more"
    )
}
pub(in crate::app) fn hud_stat_label(text: &str, begin: usize, end: usize, speed: bool) -> String {
    let (before, after) = hud_words_around(text, begin, end, 4);
    let mut sign = "";
    for word in before.iter().chain(&after) {
        if hud_says_less(word) {
            sign = "-";
            break;
        }
        if hud_says_more(word) {
            sign = "+";
            break;
        }
    }
    if sign.is_empty() {
        let mut start = begin;
        while start > 0 && !hud_ends_sentence(text.as_bytes(), start - 1) {
            start -= 1;
        }
        // Like C++, only words terminated before the number participate.
        let sentence = &text[start..begin];
        let terminated = sentence.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        if terminated
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| hud_says_less(&w.to_ascii_lowercase()))
        {
            sign = "-";
        }
    }
    format!("({sign}{})", if speed { "spd" } else { "regen" })
}
pub(in crate::app) fn hud_expand_description(text: &str, legacy: bool) -> String {
    let mut out = String::new();
    let mut marks = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with("{{")
            && let Some(end) = text[i + 2..].find("}}")
        {
            let end = i + 2 + end;
            let inner = &text[i + 2..end];
            let (kind, value) = inner.split_once('|').unwrap_or(("", inner));
            let begin = out.len();
            if kind == "speed" && legacy {
                out.push_str(
                    &value
                        .split('/')
                        .map(|v| {
                            v.parse::<f32>()
                                .map_or_else(|_| v.into(), |v| stat_value(v / 30.))
                        })
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            } else {
                out.push_str(value);
            }
            if kind == "speed" {
                marks.push((begin, out.len(), true));
            }
            i = end + 2;
        } else {
            let c = text[i..].chars().next().expect("remaining character");
            out.push(c);
            i += c.len_utf8();
        }
    }
    i = 0;
    while i < out.len() {
        if !out.as_bytes()[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let end = hud_value_end(&out, i);
        let claimed = marks
            .iter()
            .any(|(begin, stop, _)| i < *stop && *begin < end);
        let (before, after) = hud_words_around(&out, i, end, 2);
        let regen = before.first().is_some_and(|w| w == "regen")
            || before.get(1).is_some_and(|w| w == "regen")
            || after.first().is_some_and(|w| w == "regen");
        if regen && !claimed {
            marks.push((i, end, false));
        }
        i = end;
    }
    marks.sort_by_key(|(begin, _, _)| *begin);
    for (begin, end, speed) in marks.into_iter().rev() {
        let tag = hud_stat_label(&out, begin, end, speed);
        out.insert_str(end, &format!(" {tag}"));
    }
    out
}
// Match clean-main HUD total/base presentation: omitted totals fall back to
// base; default-zero totals do not claim a modifier. Legacy conversion applies
// equally to the displayed value and the temporary delta.
pub(in crate::app) fn stat_value(value: f32) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
pub(in crate::app) fn format_duration(seconds: u64) -> String {
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}
