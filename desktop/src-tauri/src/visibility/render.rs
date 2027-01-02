//! The visible text as a reader gets it: in order, with every gap marked and nothing that names
//! what was withheld.

use std::collections::HashSet;
use std::ops::Range;

use super::{Passage, Visible};

const NOTICE: &str = "Parts of this manuscript have been redacted by the author. Assess only \
    visible material. Do not infer withheld content or treat it as missing from the paper.";
const REDACTED: &str = "[REDACTED]";
const WITHHELD: &str = "[withheld]";

/// The offset after the bracket closing the one at `at`. Keys hold no brackets.
fn closing(text: &str, at: usize, open: u8, close: char) -> Option<usize> {
    (text.as_bytes().get(at) == Some(&open))
        .then(|| text[at..].find(close).map(|n| at + n + 1))
        .flatten()
}

/// The comma separated keys inside the brackets spanning `group`.
fn split(text: &str, group: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut at = group.start + 1;
    text[group.start + 1..group.end - 1]
        .split(',')
        .map(move |part| {
            let start = at + part.len() - part.trim_start().len();
            at += part.len() + 1;
            start..start + part.trim().len()
        })
        .filter(|key| !key.is_empty())
}

/// Where every label is defined (`true`) and referred to (`false`).
fn keys(text: &str) -> Vec<(Range<usize>, bool)> {
    let b = text.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while b.get(end).is_some_and(u8::is_ascii_alphabetic) {
            end += 1;
        }
        if end == i + 1 {
            i += 2;
            continue;
        }
        let name = &text[i + 1..end];
        i = end;
        let range_command = matches!(name, "crefrange" | "Crefrange");
        let refers =
            range_command || (name != "href" && (name.ends_with("ref") || name.ends_with("Ref")));
        if !refers && name != "label" {
            continue;
        }
        let space = |mut at: usize| {
            while b.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            at
        };
        let mut at = space(end + usize::from(b.get(end) == Some(&b'*')));
        if let Some(after) = closing(text, at, b'[', ']') {
            if name == "hyperref" {
                found.extend(split(text, at..after).map(|key| (key, false)));
                i = after;
                continue;
            }
            at = space(after);
        }
        for _ in 0..if range_command { 2 } else { 1 } {
            let Some(after) = closing(text, at, b'{', '}') else {
                break;
            };
            found.extend(split(text, at..after).map(|key| (key, name == "label")));
            i = after;
            at = space(after);
        }
    }
    found
}

/// A title, which has lost its command names, without the hidden keys it may hold.
fn redact_title(title: &str, hidden: &HashSet<&str>) -> String {
    title
        .split_inclusive([' ', ','])
        .map(|part| {
            let word = part.trim_end_matches([' ', ',']);
            if hidden.contains(word) {
                format!("{WITHHELD}{}", &part[word.len()..])
            } else {
                part.to_owned()
            }
        })
        .collect()
}

/// `text`, found at `at` in a passage, with the hidden keys in it blanked. A key that is only
/// partly inside is blanked too.
fn blank(text: &str, at: usize, keys: &[(Range<usize>, bool)], hidden: &[bool]) -> String {
    let mut out = text.to_owned();
    for ((key, _), hidden) in keys.iter().zip(hidden).rev() {
        let start = key.start.max(at) - at;
        let end = key.end.min(at + text.len()).saturating_sub(at);
        if *hidden && start < end {
            out.replace_range(start..end, WITHHELD);
        }
    }
    out
}

/// The keys of every passage, and which of them refer to something that is not visible.
struct Keys<'a> {
    found: Vec<Vec<(Range<usize>, bool)>>,
    hidden: HashSet<&'a str>,
}

impl Visible {
    fn keys(&self) -> Keys<'_> {
        let found: Vec<_> = self.passages.iter().map(|p| keys(&p.text)).collect();
        let pairs = || self.passages.iter().zip(&found);
        let labels: HashSet<&str> = pairs()
            .flat_map(|(p, keys)| keys.iter().filter(|k| k.1).map(|k| &p.text[k.0.clone()]))
            .collect();
        let hidden = pairs()
            .flat_map(|(p, keys)| keys.iter().filter(|k| !k.1).map(|k| &p.text[k.0.clone()]))
            .filter(|key| !labels.contains(key))
            .collect();
        Keys { found, hidden }
    }

    /// The passages `wanted`, in order under their section titles, and whether anything about
    /// them was left out.
    fn render_where(&self, wanted: impl Fn(&Passage) -> bool) -> (String, bool) {
        let Keys { found, hidden } = self.keys();
        let mut out: Vec<String> = Vec::new();
        let mut section = None;
        let mut redacted = false;
        let pairs = self.passages.iter().zip(&found).enumerate();
        for (i, (passage, keys)) in pairs.filter(|(_, (p, _))| wanted(p)) {
            if self.gaps[i] {
                out.push(REDACTED.into());
                redacted = true;
            }
            if section != Some(&passage.section) {
                section = Some(&passage.section);
                let title = self.titles.get(&passage.section).map_or("", String::as_str);
                out.push(format!("[Section: {}]", redact_title(title, &hidden)));
            }
            let blanked: Vec<bool> = keys
                .iter()
                .map(|(key, label)| !label && hidden.contains(&passage.text[key.clone()]))
                .collect();
            redacted |= blanked.contains(&true);
            out.push(blank(&passage.text, 0, keys, &blanked).trim().to_owned());
        }
        (out.join("\n"), redacted)
    }

    /// The passages in order, under their section titles.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn render(&self) -> String {
        let (mut body, _) = self.render_where(|_| true);
        if self.trailing_gap {
            body = if body.is_empty() {
                REDACTED.into()
            } else {
                format!("{body}\n{REDACTED}")
            };
        }
        if self.redacted() {
            format!("{NOTICE}\n\n{body}")
        } else {
            body
        }
    }

    /// One section as `render` shows it, or `None` if it is not visible.
    pub(crate) fn render_section(&self, id: &str) -> Option<String> {
        if !self.passages.iter().any(|p| p.section == id) {
            return None;
        }
        let (body, redacted) = self.render_where(|p| p.section == id);
        Some(if redacted {
            format!("{NOTICE}\n\n{body}")
        } else {
            body
        })
    }

    /// One section's text as it may be read, without its heading line.
    pub(crate) fn section_text(&self, id: &str) -> String {
        let (body, _) = self.render_where(|p| p.section == id);
        let lines = body.lines().filter(|l| !l.starts_with("[Section: "));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Whether anything of the manuscript is left out.
    pub(crate) fn redacted(&self) -> bool {
        self.withheld > 0
            || !self.keys().hidden.is_empty()
            || self.trailing_gap
            || self.gaps.contains(&true)
    }

    /// The visible sections in order: id, title as it may be shown, file and first line.
    pub(crate) fn sections(&self) -> Vec<(String, String, String, usize)> {
        let hidden = self.keys().hidden;
        let mut seen = HashSet::new();
        self.passages
            .iter()
            .filter(|p| seen.insert(p.section.as_str()))
            .map(|p| {
                let title = self.titles.get(&p.section).map_or("", String::as_str);
                (
                    p.section.clone(),
                    redact_title(title, &hidden),
                    p.path.clone(),
                    p.line,
                )
            })
            .collect()
    }

    /// The bytes `range` of one passage as they may be shown.
    pub(crate) fn excerpt(&self, passage: usize, range: Range<usize>) -> Option<String> {
        let Keys { found, hidden } = self.keys();
        let text = &self.passages.get(passage)?.text;
        let keys = &found[passage];
        let blanked: Vec<bool> = keys
            .iter()
            .map(|(key, label)| !label && hidden.contains(&text[key.clone()]))
            .collect();
        Some(blank(text.get(range.clone())?, range.start, keys, &blanked))
    }

    /// Text from elsewhere, such as a reviewer's comment, without the keys that are hidden here.
    pub(crate) fn redact(&self, text: &str) -> String {
        let hidden = self.keys().hidden;
        hidden
            .iter()
            .filter(|key| !key.is_empty())
            .fold(text.to_owned(), |text, key| text.replace(key, WITHHELD))
    }
}
