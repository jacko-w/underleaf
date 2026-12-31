//! LaTeX reduced to plain prose, with a map back to the source. Whatever is not plainly prose
//! becomes `▢`, and a paragraph that cannot be read for certain is left out.

use std::ops::Range;

use crate::visibility::Passage;

pub(crate) const PLACEHOLDER: char = '▢';

/// Commands whose argument is part of the sentence.
const KEPT: [&str; 6] = ["textbf", "textit", "emph", "underline", "textsc", "text"];
const HEADINGS: [&str; 10] = [
    "part",
    "addpart",
    "chapter",
    "addchap",
    "section",
    "addsec",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];
/// Environments whose content is prose.
const PROSE: [&str; 17] = [
    "document",
    "abstract",
    "itemize",
    "enumerate",
    "description",
    "quote",
    "quotation",
    "center",
    "theorem",
    "lemma",
    "proposition",
    "corollary",
    "definition",
    "remark",
    "example",
    "proof",
    "conjecture",
];

/// A stretch of `text` that is one stretch of the file. All offsets count UTF-16 units.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    text: usize,
    source: usize,
    len: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Paragraph {
    pub(crate) text: String,
    map: Vec<Run>,
}

impl Paragraph {
    /// Where the bytes `range` of `text` are in the file, if they are there in one piece.
    pub(crate) fn source(&self, range: Range<usize>) -> Option<Range<usize>> {
        let from = self.text.get(..range.start)?.encode_utf16().count();
        let len = self.text.get(range)?.encode_utf16().count();
        let run = self
            .map
            .iter()
            .find(|r| r.text <= from && from < r.text + r.len)?;
        (len > 0 && from + len <= run.text + run.len)
            .then(|| run.source + from - run.text..run.source + from - run.text + len)
    }
}

/// One paragraph being collected: characters and where they came from.
#[derive(Default)]
struct Draft {
    chars: Vec<(char, Option<usize>)>,
    broken: bool,
}

impl Draft {
    fn space(&mut self, at: usize) {
        if !self.chars.is_empty() && self.chars.last().is_some_and(|c| c.0 != ' ') {
            self.chars.push((' ', Some(at)));
        }
    }

    fn placeholder(&mut self) {
        // Adjacent placeholders, with or without space between them, say no more than one.
        let mut last = self.chars.iter().rev().skip_while(|c| c.0 == ' ');
        if last.next().is_some_and(|c| c.0 == PLACEHOLDER) {
            while self.chars.last().is_some_and(|c| c.0 == ' ') {
                self.chars.pop();
            }
        } else {
            self.chars.push((PLACEHOLDER, None));
        }
    }

    fn finish(mut self, out: &mut Vec<Paragraph>) {
        while self.chars.last().is_some_and(|c| c.0 == ' ') {
            self.chars.pop();
        }
        let mut text = String::new();
        let mut map: Vec<Run> = Vec::new();
        let mut units = 0;
        for (c, source) in self.chars {
            let len = c.len_utf16();
            if let Some(source) = source {
                match map.last_mut() {
                    Some(run) if run.text + run.len == units && run.source + run.len == source => {
                        run.len += len;
                    }
                    _ => map.push(Run {
                        text: units,
                        source,
                        len,
                    }),
                }
            }
            units += len;
            text.push(c);
        }
        let words = text
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphabetic))
            .count();
        if !self.broken && words >= 3 {
            out.push(Paragraph { text, map });
        }
    }
}

/// An open brace group.
enum Frame {
    Group,
    Heading,
    /// The sentence around a footnote, set aside while the footnote is read.
    Footnote(Draft),
}

/// Whether the line break at `newline` is followed by a blank line.
fn ends_paragraph(text: &str, newline: usize) -> bool {
    text[newline + 1..]
        .trim_start_matches([' ', '\t', '\r'])
        .starts_with('\n')
}

/// The offset of the next line break that starts a blank line, or the end.
fn blank_line(text: &str, from: usize) -> usize {
    text[from..]
        .match_indices('\n')
        .map(|(at, _)| from + at)
        .find(|&at| ends_paragraph(text, at))
        .unwrap_or(text.len())
}

/// The offset after the delimiter matching the one at `at`.
fn group(text: &str, at: usize, open: u8, close: u8) -> Option<usize> {
    let b = text.as_bytes();
    if b.get(at) != Some(&open) {
        return None;
    }
    let (mut depth, mut braces, mut i) = (0, 0, at);
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if open == b'[' && c == b'{' {
            braces += 1;
        } else if open == b'[' && c == b'}' {
            braces -= 1;
        } else if c == open && braces == 0 {
            depth += 1;
        } else if c == close && braces == 0 {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
        i += 1;
    }
    None
}

/// Past spaces and at most one line break: where an argument may still follow.
fn gap(text: &str, at: usize) -> usize {
    let b = text.as_bytes();
    let (mut i, mut lines) = (at, 0);
    while let Some(&c) = b.get(i) {
        if !c.is_ascii_whitespace() || (c == b'\n' && lines == 1) {
            break;
        }
        lines += usize::from(c == b'\n');
        i += 1;
    }
    i
}

/// Past a `*` and any `[...]`.
fn options(text: &str, mut at: usize) -> usize {
    at += usize::from(text.as_bytes().get(at) == Some(&b'*'));
    while let Some(end) = group(text, gap(text, at), b'[', b']') {
        at = end;
    }
    at
}

/// Past every argument a command could have. `None` if one is never closed.
fn arguments(text: &str, mut at: usize) -> Option<usize> {
    at += usize::from(text.as_bytes().get(at) == Some(&b'*'));
    loop {
        let next = gap(text, at);
        at = match text.as_bytes().get(next) {
            Some(b'{') => group(text, next, b'{', b'}')?,
            // An unmatched bracket is just text.
            Some(b'[') => match group(text, next, b'[', b']') {
                Some(end) => end,
                None => return Some(at),
            },
            _ => return Some(at),
        };
    }
}

/// Commands whose arguments name keys, files, addresses, counters or lengths, never a result.
fn holds_no_result(name: &str) -> bool {
    name.ends_with("ref")
        || name.ends_with("Ref")
        || name.ends_with("range")
        || name.contains("cite")
        || name.contains("Cite")
        || matches!(
            name,
            "label"
                | "includegraphics"
                | "input"
                | "include"
                | "subfile"
                | "begin"
                | "end"
                | "url"
                | "path"
                | "href"
                | "numlist"
                | "setcounter"
                | "addtocounter"
                | "numberwithin"
                | "tag"
                | "setlength"
                | "addtolength"
                | "vspace"
                | "hspace"
                | "rule"
                | "parbox"
                | "raisebox"
                | "resizebox"
                | "scalebox"
                | "linespread"
                | "setstretch"
                | "fontsize"
                | "geometry"
                | "usepackage"
                | "documentclass"
                | "newcommand"
                | "renewcommand"
        )
}

/// The stretches of `text`, in bytes, taken by such commands and their arguments. An argument
/// that is never closed takes the rest of the text.
pub(crate) fn protected(text: &str) -> Vec<Range<usize>> {
    let b = text.as_bytes();
    let mut out = Vec::new();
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
        if holds_no_result(name) {
            let delimiter = gap(text, end);
            let after = if matches!(name, "url" | "path") && b.get(delimiter) != Some(&b'{') {
                delimited(text, delimiter)
            } else {
                arguments(text, end)
            };
            out.push(i..after.unwrap_or(text.len()));
        }
        i = end;
    }
    out
}

/// The offset after `\verb|...|` and the like, on one line.
fn delimited(text: &str, at: usize) -> Option<usize> {
    let open = text[at..].chars().next()?;
    if open == '{' {
        return group(text, at, b'{', b'}');
    }
    let rest = &text[at + open.len_utf8()..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    Some(at + open.len_utf8() + line.find(open)? + open.len_utf8())
}

/// The offset after the `\end{name}` closing an environment whose content starts at `from`.
fn environment_end(text: &str, from: usize, name: &str) -> Option<usize> {
    let (begin, end) = (format!("\\begin{{{name}}}"), format!("\\end{{{name}}}"));
    let (mut depth, mut at) = (1, from);
    loop {
        let close = at + text[at..].find(&end)?;
        depth += text[at..close].matches(&begin).count();
        depth -= 1;
        at = close + end.len();
        if depth == 0 {
            return Some(at);
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    draft: Draft,
    frames: Vec<Frame>,
    out: Vec<Paragraph>,
}

impl Reader<'_> {
    fn end_paragraph(&mut self) {
        // A group that is still open makes this paragraph, and the next, unreadable.
        let open = !self.frames.is_empty();
        self.draft.broken |= open;
        std::mem::take(&mut self.draft).finish(&mut self.out);
        self.draft.broken = open;
    }

    fn open(&mut self, frame: Frame) {
        self.frames.push(frame);
    }

    fn close(&mut self) {
        match self.frames.pop() {
            Some(Frame::Group) => {}
            Some(Frame::Heading) => self.end_paragraph(),
            Some(Frame::Footnote(around)) => {
                std::mem::replace(&mut self.draft, around).finish(&mut self.out);
            }
            None => self.draft.broken = true,
        }
    }

    /// Gives up on the paragraph and skips to its end.
    fn broken(&mut self, at: usize) -> usize {
        self.draft.broken = true;
        blank_line(self.text, at)
    }

    /// `$`, `$$`, `\(` or `\[`: maths has to close before the paragraph ends.
    fn maths(&mut self, from: usize, close: &str) -> usize {
        let limit = blank_line(self.text, from);
        let b = self.text.as_bytes();
        let mut i = from;
        while i < limit {
            if b[i..].starts_with(close.as_bytes()) {
                self.draft.placeholder();
                return i + close.len();
            }
            i += if b[i] == b'\\' { 2 } else { 1 };
        }
        self.broken(from)
    }

    /// A control sequence whose backslash is at `at`. Returns where to go on.
    fn command(&mut self, at: usize) -> usize {
        let text = self.text;
        let b = text.as_bytes();
        let mut end = at + 1;
        while b
            .get(end)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'@')
        {
            end += 1;
        }
        if end == at + 1 {
            return self.symbol(at);
        }
        let name = &text[at + 1..end];
        match name {
            "begin" | "end" => return self.environment(name == "begin", end),
            "item" => {
                self.end_paragraph();
                return options(text, end);
            }
            "par" => {
                self.end_paragraph();
                return end;
            }
            "footnote" => {
                let open = gap(text, options(text, end));
                if b.get(open) == Some(&b'{') {
                    let around = std::mem::take(&mut self.draft);
                    self.open(Frame::Footnote(around));
                    return open + 1;
                }
            }
            "verb" | "lstinline" | "mintinline" | "url" | "path" => {
                let mut start = end + usize::from(b.get(end) == Some(&b'*'));
                if name != "verb" {
                    start = gap(text, options(text, start));
                }
                if name == "mintinline" {
                    start = group(text, start, b'{', b'}').map_or(start, |e| gap(text, e));
                }
                return match delimited(text, start) {
                    Some(after) => {
                        self.draft.placeholder();
                        after
                    }
                    None => self.broken(end),
                };
            }
            _ if KEPT.contains(&name) => {
                let open = gap(text, end);
                if b.get(open) == Some(&b'{') {
                    self.open(Frame::Group);
                    return open + 1;
                }
            }
            _ if HEADINGS.contains(&name) => {
                let open = gap(text, options(text, end));
                if b.get(open) == Some(&b'{') {
                    self.end_paragraph();
                    self.open(Frame::Heading);
                    return open + 1;
                }
            }
            _ => {}
        }
        match arguments(text, end) {
            Some(after) => {
                self.draft.placeholder();
                after
            }
            None => self.broken(end),
        }
    }

    /// A control symbol such as `\%`, `\\`, `\[` or an accent.
    fn symbol(&mut self, at: usize) -> usize {
        let text = self.text;
        let Some(c) = text[at + 1..].chars().next() else {
            self.draft.placeholder();
            return text.len();
        };
        let end = at + 1 + c.len_utf8();
        match c {
            '(' => return self.maths(end, "\\)"),
            '[' => return self.maths(end, "\\]"),
            ')' | ']' => return self.broken(end),
            _ => {}
        }
        self.draft.placeholder();
        match c {
            '\\' => options(text, end),
            // An accent takes the letter it sits on with it.
            '\'' | '`' | '"' | '^' | '~' | '=' | '.' => {
                let next = gap(text, end);
                match text[next..].chars().next() {
                    Some('{') => group(text, next, b'{', b'}').unwrap_or(end),
                    Some(letter) if letter.is_alphabetic() => next + letter.len_utf8(),
                    _ => end,
                }
            }
            _ => end,
        }
    }

    fn environment(&mut self, begin: bool, at: usize) -> usize {
        let text = self.text;
        let open = gap(text, at);
        let Some(close) = group(text, open, b'{', b'}') else {
            return self.broken(at);
        };
        let name = text[open + 1..close - 1].trim();
        if PROSE.contains(&name.trim_end_matches('*')) {
            self.end_paragraph();
            return if begin { options(text, close) } else { close };
        }
        if !begin {
            // Everything before this belonged to the environment, not to the text.
            self.draft = Draft::default();
            self.frames.clear();
            self.out.clear();
            return close;
        }
        match environment_end(text, close, name) {
            Some(after) => {
                self.draft.placeholder();
                after
            }
            None => {
                self.draft.broken = true;
                text.len()
            }
        }
    }
}

/// The paragraphs of a passage, split at blank lines.
pub(crate) fn paragraphs(passage: &Passage) -> Vec<Paragraph> {
    let text = passage.text.as_str();
    let mut reader = Reader {
        text,
        draft: Draft::default(),
        frames: Vec::new(),
        out: Vec::new(),
    };
    let (mut i, mut counted, mut source) = (0, 0, passage.from);
    while let Some(c) = text[i..].chars().next() {
        source += text[counted..i].encode_utf16().count();
        counted = i;
        let next = i + c.len_utf8();
        i = match c {
            '\n' if ends_paragraph(text, i) => {
                reader.end_paragraph();
                next
            }
            '\\' => reader.command(i),
            '$' if text[next..].starts_with('$') => reader.maths(next + 1, "$$"),
            '$' => reader.maths(next, "$"),
            '{' => {
                reader.open(Frame::Group);
                next
            }
            '}' => {
                reader.close();
                next
            }
            '&' | '#' => {
                reader.draft.placeholder();
                next
            }
            '~' => {
                reader.draft.chars.push((' ', Some(source)));
                next
            }
            c if c.is_whitespace() => {
                reader.draft.space(source);
                next
            }
            c => {
                reader.draft.chars.push((c, Some(source)));
                next
            }
        };
    }
    reader.end_paragraph();
    reader.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passage(text: &str, from: usize) -> Passage {
        Passage {
            section: "s".into(),
            path: "main.tex".into(),
            from,
            to: from + text.encode_utf16().count(),
            line: 1,
            text: text.into(),
        }
    }

    fn texts(source: &str) -> Vec<String> {
        paragraphs(&passage(source, 0))
            .into_iter()
            .map(|p| p.text)
            .collect()
    }

    #[test]
    fn keeps_prose_and_masks_everything_else() {
        let source = "\\section{The first results}\nWe \\textbf{clearly \\emph{see} it} in \
            Figure~\\ref{fig:a} and $x^2$ \\cite[p.~2]{key} too.\n\n\
            \\begin{figure}\n\\includegraphics{a}\n\n\\caption{Secret words in caption}\n\\end{figure}\n\n\
            \\mystery[opt]{hidden argument words} After an unknown macro here.\n\
            \\begin{theorem}[Named]\nEvery prime is rather odd.\n\\end{theorem}";
        assert_eq!(
            texts(source),
            [
                "The first results",
                "We clearly see it in Figure ▢ and ▢ too.",
                "▢ After an unknown macro here.",
                "Every prime is rather odd.",
            ]
        );
    }

    #[test]
    fn masks_unicode_maths_verbatim_and_lists() {
        assert_eq!(
            texts("The value 𝛼 is \\(\\alpha_{𝛼}\\) as shown \\verb|a{b$| here."),
            ["The value 𝛼 is ▢ as shown ▢ here."]
        );
        assert_eq!(
            texts(
                "\\begin{itemize}\n\\item[Label] The first item here\n\\item The second item here\n\
                 \\end{itemize}\n\\begin{equation}\na = b\n\\end{equation}"
            ),
            ["The first item here", "The second item here"]
        );
        assert_eq!(
            texts("It is a na\\\"ive idea, 50\\% of it \\\\[2pt] anyway."),
            ["It is a na▢ve idea, 50▢ of it ▢ anyway."]
        );
    }

    #[test]
    fn footnotes_are_read_apart_from_their_sentence() {
        assert_eq!(
            texts("The model works\\footnote{It was tested twice.} very well."),
            ["It was tested twice.", "The model works very well."]
        );
    }

    #[test]
    fn skips_what_cannot_be_read() {
        assert_eq!(
            texts("An open $ sign in this one.\n\nBut this one is fine."),
            ["But this one is fine."]
        );
        assert!(texts("An unbalanced {brace in this text.").is_empty());
        assert!(texts("A stray brace} in this text.").is_empty());
        assert_eq!(
            texts("{\\small Words in an open group.\n\nStill inside} the group.\n\nA normal paragraph follows."),
            ["A normal paragraph follows."]
        );
        assert!(
            texts("\\begin{tabular}{cc}\nnot prose at all").is_empty(),
            "an unclosed environment"
        );
        assert_eq!(
            texts("cells that are not prose\n\\end{tabular}\nThen real prose follows here."),
            ["Then real prose follows here."]
        );
        assert!(texts("Too short.\n\n\\[ a \\]").is_empty());
    }

    #[test]
    fn finds_the_arguments_that_hold_no_result() {
        let source = "In \\ref{fig:2} and \\citep[p.~5]{x2020}, \\textbf{3} rose \\hspace*{2cm} \
            \\url|a/1| to \\num{4}.";
        let found: Vec<&str> = protected(source).into_iter().map(|r| &source[r]).collect();
        assert_eq!(
            found,
            [
                "\\ref{fig:2}",
                "\\citep[p.~5]{x2020}",
                "\\hspace*{2cm}",
                "\\url|a/1|",
            ]
        );
        let open = protected("see \\label{open 12");
        assert_eq!((open[0].start, open[0].end), (4, 18));
    }

    #[test]
    fn maps_text_back_to_utf16_source_offsets() {
        let source = "𝛼 is a \\emph{big} deal~now,\nand so   on.";
        let found = paragraphs(&passage(source, 100));
        let p = &found[0];
        assert_eq!(p.text, "𝛼 is a big deal now, and so on.");
        let in_source = |needle: &str| {
            let at = p.text.find(needle).unwrap();
            let range = p.source(at..at + needle.len())?;
            let units: Vec<u16> = source.encode_utf16().collect();
            Some(String::from_utf16(&units[range.start - 100..range.end - 100]).unwrap())
        };
        assert_eq!(in_source("is a").unwrap(), "is a");
        assert_eq!(in_source("big").unwrap(), "big");
        assert_eq!(in_source("deal now").unwrap(), "deal~now");
        assert_eq!(in_source("now, and").unwrap(), "now,\nand");
        assert_eq!(in_source("a big"), None, "crosses a command");
        assert_eq!(in_source("so on"), None, "crosses collapsed space");
    }
}
