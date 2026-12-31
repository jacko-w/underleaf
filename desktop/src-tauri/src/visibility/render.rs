//! The visible text as a reader gets it: in order, with every gap marked and nothing that names
//! what was withheld.

use std::collections::HashSet;
use std::ops::Range;

use super::Visible;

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

impl Visible {
    /// The passages in order, under their section titles.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn render(&self) -> String {
        let found: Vec<_> = self.passages.iter().map(|p| keys(&p.text)).collect();
        let pairs = || self.passages.iter().zip(&found);
        let labels: HashSet<&str> = pairs()
            .flat_map(|(p, keys)| keys.iter().filter(|k| k.1).map(|k| &p.text[k.0.clone()]))
            .collect();
        let hidden: HashSet<&str> = pairs()
            .flat_map(|(p, keys)| keys.iter().filter(|k| !k.1).map(|k| &p.text[k.0.clone()]))
            .filter(|key| !labels.contains(key))
            .collect();

        let mut out: Vec<String> = Vec::new();
        let mut section = None;
        for (i, (passage, keys)) in pairs().enumerate() {
            if self.gaps[i] {
                out.push(REDACTED.into());
            }
            if section != Some(&passage.section) {
                section = Some(&passage.section);
                let title = self.titles.get(&passage.section).map_or("", String::as_str);
                out.push(format!("[Section: {}]", redact_title(title, &hidden)));
            }
            let mut text = passage.text.clone();
            for (key, label) in keys.iter().rev() {
                if !label && hidden.contains(&passage.text[key.clone()]) {
                    text.replace_range(key.clone(), WITHHELD);
                }
            }
            out.push(text.trim().to_owned());
        }
        if self.trailing_gap {
            out.push(REDACTED.into());
        }
        let redacted = self.withheld > 0
            || !hidden.is_empty()
            || self.trailing_gap
            || self.gaps.contains(&true);
        let body = out.join("\n");
        if redacted {
            format!("{NOTICE}\n\n{body}")
        } else {
            body
        }
    }
}
