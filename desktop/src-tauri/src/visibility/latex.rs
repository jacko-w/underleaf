//! Just enough LaTeX reading to split a file into sections without guessing wrong: what TeX
//! skips, where headings and includes are, and which constructs make that unknowable.

use std::collections::HashSet;
use std::ops::Range;

const SECTIONS: [(&str, u8); 10] = [
    ("part", 0),
    ("addpart", 0),
    ("chapter", 1),
    ("addchap", 1),
    ("section", 2),
    ("addsec", 2),
    ("subsection", 3),
    ("subsubsection", 4),
    ("paragraph", 5),
    ("subparagraph", 6),
];
const INCLUDES: [&str; 4] = ["input", "include", "subfile", "subfileinclude"];
/// File-reading commands that are not followed.
const UNFOLLOWED: [&str; 9] = [
    "import",
    "subimport",
    "inputfrom",
    "subinputfrom",
    "includefrom",
    "subincludefrom",
    "InputIfFileExists",
    "@input",
    "@@input",
];
const CONDITIONALS: [&str; 30] = [
    "if",
    "ifcat",
    "ifnum",
    "ifdim",
    "ifodd",
    "ifvmode",
    "ifhmode",
    "ifmmode",
    "ifinner",
    "ifvoid",
    "ifhbox",
    "ifvbox",
    "ifx",
    "ifeof",
    "iftrue",
    "iffalse",
    "ifcase",
    "ifdefined",
    "ifcsname",
    "iffontchar",
    "ifincsname",
    "ifpdf",
    "ifxetex",
    "ifluatex",
    "ifPDFTeX",
    "ifXeTeX",
    "ifLuaTeX",
    "iftutex",
    "ifpdfoutput",
    "ifhtml",
];
const VERBATIM: [&str; 8] = [
    "verbatim",
    "verbatim*",
    "Verbatim",
    "Verbatim*",
    "lstlisting",
    "minted",
    "filecontents",
    "filecontents*",
];

/// A conditional closed by `\fi`, as far as the name tells.
fn conditional(name: &str, ifs: &HashSet<String>) -> bool {
    CONDITIONALS.contains(&name) || ifs.contains(name) || name.starts_with("if@")
}

fn word_end(b: &[u8], mut i: usize) -> usize {
    while b
        .get(i)
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'@')
    {
        i += 1;
    }
    i
}

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

fn line_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |n| i + n)
}

/// Every control word, with the offsets of its backslash and of the byte after it.
fn words(b: &[u8], range: Range<usize>) -> impl Iterator<Item = (usize, usize, &str)> {
    let mut i = range.start;
    std::iter::from_fn(move || {
        while i < range.end {
            if b[i] != b'\\' {
                i += 1;
                continue;
            }
            let start = i;
            let end = word_end(b, i + 1);
            if end == start + 1 {
                i += 2;
                continue;
            }
            i = end;
            let name = std::str::from_utf8(&b[start + 1..end]).expect("ascii");
            return Some((start, end, name));
        }
        None
    })
}

/// The offset after the delimiter matching the one at `at`.
fn group(b: &[u8], at: usize, open: u8, close: u8) -> Option<usize> {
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
        // A `]` inside braces does not end an optional argument.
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

/// The `{name}` after `at`, and the offset after it.
fn braced(b: &[u8], at: usize) -> Option<(&str, usize)> {
    let start = skip_space(b, at);
    let end = group(b, start, b'{', b'}')?;
    let name = std::str::from_utf8(&b[start + 1..end - 1]).ok()?;
    Some((name.trim(), end))
}

// ---------------------------------------------------------------------------
// What TeX skips
// ---------------------------------------------------------------------------

struct Lexed {
    /// Bytes TeX never typesets, shown as spaces.
    hidden: Vec<bool>,
    /// The source with those bytes and all verbatim content blanked, offsets unchanged.
    code: Vec<u8>,
    /// From here on the file cannot be understood.
    lost: Option<usize>,
}

impl Lexed {
    fn blank(&mut self, range: Range<usize>) {
        for c in &mut self.code[range] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    }

    fn hide(&mut self, range: Range<usize>) {
        self.hidden[range.clone()].fill(true);
        self.blank(range);
    }
}

/// Skips a false branch: the end of its `\else`, if any, and the span of its `\fi`.
/// `None` when nesting cannot be determined.
fn false_branch(
    b: &[u8],
    from: usize,
    ifs: &HashSet<String>,
) -> Option<(Option<usize>, Range<usize>)> {
    let (mut depth, mut alternative, mut i) = (1, None, from);
    while i < b.len() {
        match b[i] {
            b'%' => i = line_end(b, i),
            b'\\' => {
                let end = word_end(b, i + 1);
                if end == i + 1 {
                    i += 2;
                    continue;
                }
                let name = std::str::from_utf8(&b[i + 1..end]).expect("ascii");
                if conditional(name, ifs) {
                    depth += 1;
                } else if name == "fi" {
                    depth -= 1;
                    if depth == 0 {
                        return Some((alternative, i..end));
                    }
                } else if name == "else" && depth == 1 {
                    alternative = Some(end);
                } else if name.starts_with("if") && name != "iff" {
                    return None;
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    None
}

/// Whether `\iffalse` here is being copied by `\let` rather than run.
fn is_let_operand(code: &[u8], at: usize) -> bool {
    let before = code[..at].trim_ascii_end();
    if before.ends_with(b"\\let") {
        return true;
    }
    let before = before.strip_suffix(b"=").unwrap_or(before).trim_ascii_end();
    before
        .iter()
        .rposition(|&c| c == b'\\')
        .is_some_and(|slash| {
            word_end(before, slash + 1) == before.len()
                && before[..slash].trim_ascii_end().ends_with(b"\\let")
        })
}

/// Skips `\verb`-like arguments, whose `%` is no comment.
fn inline_verbatim(out: &mut Lexed, b: &[u8], name: &str, end: usize) -> usize {
    let line = line_end(b, end);
    let mut i = end;
    if matches!(name, "verb" | "lstinline" | "mintinline") && b.get(i) == Some(&b'*') {
        i += 1;
    }
    if matches!(name, "lstinline" | "mintinline") {
        if let Some(after) = group(b, i, b'[', b']') {
            i = after;
        }
        if name == "mintinline" {
            match group(b, i, b'{', b'}') {
                Some(after) => i = after,
                None => return end,
            }
        }
    }
    let link = matches!(name, "url" | "path" | "href");
    if link {
        while matches!(b.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
    }
    let braces = name != "verb" && b.get(i) == Some(&b'{');
    let close = if braces {
        group(&b[..line], i, b'{', b'}').map(|e| e - 1)
    } else if link && b.get(i) != Some(&b'|') {
        None
    } else {
        b.get(i).and_then(|&delimiter| {
            b.get(i + 1..line)?
                .iter()
                .position(|&c| c == delimiter)
                .map(|n| i + 1 + n)
        })
    };
    match close {
        Some(close) => {
            out.blank(i + 1..close);
            close + 1
        }
        None => end,
    }
}

fn lex(text: &str, definitions: &Definitions) -> Lexed {
    let b = text.as_bytes();
    let mut out = Lexed {
        hidden: vec![false; b.len()],
        code: b.to_vec(),
        lost: None,
    };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let end = line_end(b, i);
                out.hide(i..end);
                i = end;
            }
            b'\\' => {
                let end = word_end(b, i + 1);
                if end == i + 1 {
                    i += 2;
                    continue;
                }
                let name = &text[i + 1..end];
                let mut next = end;
                match name {
                    "verb" | "lstinline" | "mintinline" | "url" | "path" | "href" => {
                        next = inline_verbatim(&mut out, b, name, end);
                    }
                    "begin" => {
                        if let Some((env, after)) = braced(b, end) {
                            let excluded = env == "comment" || definitions.excluded.contains(env);
                            if excluded || VERBATIM.contains(&env) {
                                let close = format!("\\end{{{env}}}");
                                let Some(at) = text[after..].find(&close).map(|n| after + n) else {
                                    out.hide(i..b.len());
                                    out.lost = Some(i);
                                    break;
                                };
                                if excluded {
                                    out.hide(i..at + close.len());
                                    next = at + close.len();
                                } else {
                                    out.blank(after..at);
                                    next = at;
                                }
                            }
                        }
                    }
                    "iffalse" if !is_let_operand(&out.code, i) => {
                        match false_branch(b, end, &definitions.ifs) {
                            Some((Some(alternative), fi)) => {
                                out.hide(i..alternative);
                                out.hide(fi);
                                next = alternative;
                            }
                            Some((None, fi)) => {
                                out.hide(i..fi.end);
                                next = fi.end;
                            }
                            None => {
                                out.hide(i..b.len());
                                out.lost = Some(i);
                                break;
                            }
                        }
                    }
                    "endinput" => {
                        out.hide(i..b.len());
                        break;
                    }
                    _ => {}
                }
                i = next;
            }
            _ => i += 1,
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Macro definitions
// ---------------------------------------------------------------------------

struct Definition {
    name: String,
    body: Range<usize>,
    end: usize,
}

/// The control word or `{control word}` after `at`.
fn macro_name(b: &[u8], at: usize) -> Option<(String, usize)> {
    let mut i = skip_space(b, at);
    if b.get(i) == Some(&b'{') {
        let (name, end) = braced(b, i)?;
        return Some((name.strip_prefix('\\')?.to_owned(), end));
    }
    if b.get(i) != Some(&b'\\') {
        return None;
    }
    let mut end = word_end(b, i + 1).max((i + 2).min(b.len()));
    let mut name = std::str::from_utf8(&b[i + 1..end]).ok()?.to_owned();
    if name == "csname" {
        i = skip_space(b, end);
        let length = b[i..].windows(10).position(|w| w == b"\\endcsname")?;
        name = std::str::from_utf8(&b[i..i + length])
            .ok()?
            .trim()
            .to_owned();
        end = i + length + 10;
    }
    Some((name, end))
}

/// Parses the definition made by `command`, whose name ends at `at`.
fn definition(b: &[u8], command: &str, at: usize) -> Option<Definition> {
    let at = at + usize::from(b.get(at) == Some(&b'*'));
    let optional = |mut i: usize| {
        while let Some(end) = group(b, skip_space(b, i), b'[', b']') {
            i = end;
        }
        i
    };
    let body = |i: usize| {
        let start = skip_space(b, i);
        group(b, start, b'{', b'}').map(|end| start..end)
    };
    let (name, range) = match command {
        "newcommand"
        | "renewcommand"
        | "providecommand"
        | "DeclareRobustCommand"
        | "newrobustcmd"
        | "renewrobustcmd"
        | "providerobustcmd" => {
            let (name, i) = macro_name(b, at)?;
            (name, body(optional(i))?)
        }
        "NewDocumentCommand"
        | "RenewDocumentCommand"
        | "ProvideDocumentCommand"
        | "DeclareDocumentCommand"
        | "NewExpandableDocumentCommand" => {
            let (name, i) = macro_name(b, at)?;
            (name, body(body(i)?.end)?)
        }
        "def" | "gdef" | "edef" | "xdef" => {
            let (name, mut i) = macro_name(b, at)?;
            while i < b.len() && b[i] != b'{' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            (name, body(i)?)
        }
        "csdef" | "csgdef" | "csedef" | "@namedef" => {
            let (name, i) = braced(b, at)?;
            (name.to_owned(), body(i)?)
        }
        "let" => {
            let (name, mut i) = macro_name(b, at)?;
            i = skip_space(b, i);
            if b.get(i) == Some(&b'=') {
                i = skip_space(b, i + 1);
            }
            let end = match b.get(i) {
                Some(b'\\') => word_end(b, i + 1).max(i + 2),
                Some(_) => i + 1,
                None => return None,
            };
            (name, i..end.min(b.len()))
        }
        "newenvironment"
        | "renewenvironment"
        | "NewDocumentEnvironment"
        | "RenewDocumentEnvironment"
        | "DeclareDocumentEnvironment" => {
            let (name, i) = braced(b, at)?;
            let i = if command.ends_with("DocumentEnvironment") {
                body(i)?.end
            } else {
                optional(i)
            };
            let begin = body(i)?;
            let end = body(begin.end)?.end;
            (name.to_owned(), begin.start..end)
        }
        _ => return None,
    };
    Some(Definition {
        name,
        end: range.end,
        body: range,
    })
}

fn level(name: &str) -> Option<u8> {
    SECTIONS.iter().find(|(n, _)| *n == name).map(|s| s.1)
}

fn structural(name: &str) -> bool {
    level(name).is_some() || INCLUDES.contains(&name) || UNFOLLOWED.contains(&name)
}

/// What the project's own files define that changes how text must be read.
#[derive(Default)]
pub(super) struct Definitions {
    /// Commands and environments that start sections or read files, directly or not.
    macros: HashSet<String>,
    /// `\newif` conditionals.
    ifs: HashSet<String>,
    /// `\excludecomment` environments.
    excluded: HashSet<String>,
}

impl Definitions {
    pub(super) fn scan(sources: &[String]) -> Self {
        let mut out = Self::default();
        let mut bodies: Vec<(String, Vec<u8>)> = Vec::new();
        for text in sources {
            let mut code = text.clone().into_bytes();
            // Comments only: a definition must be found wherever it is.
            let mut i = 0;
            while i < code.len() {
                match code[i] {
                    b'\\' => i += 2,
                    b'%' => {
                        let end = line_end(&code, i);
                        code[i..end].fill(b' ');
                        i = end;
                    }
                    _ => i += 1,
                }
            }
            for (_, end, name) in words(&code, 0..code.len()) {
                if name == "newif" {
                    if let Some((defined, _)) = macro_name(&code, end) {
                        out.ifs.insert(defined);
                    }
                } else if name == "excludecomment" {
                    if let Some((env, _)) = braced(&code, end) {
                        out.excluded.insert(env.to_owned());
                    }
                } else if let Some(d) = definition(&code, name, end) {
                    if !structural(&d.name) && d.name != "begin" && d.name != "end" {
                        bodies.push((d.name, code[d.body].to_vec()));
                    }
                }
            }
        }
        // A macro that uses such a macro is one too.
        loop {
            let before = out.macros.len();
            for (name, body) in &bodies {
                if !out.macros.contains(name) && out.changes_structure(body) {
                    out.macros.insert(name.clone());
                }
            }
            if out.macros.len() == before {
                return out;
            }
        }
    }

    fn changes_structure(&self, b: &[u8]) -> bool {
        let csname = words(b, 0..b.len()).any(|w| w.2 == "csname")
            && ["section", "chapter", "part", "paragraph"]
                .iter()
                .any(|s| b.windows(s.len()).any(|w| w == s.as_bytes()));
        csname
            || words(b, 0..b.len()).any(|(_, end, name)| {
                structural(name)
                    || name == "@startsection"
                    || self.macros.contains(name)
                    || ((name == "begin" || name == "end")
                        && braced(b, end).is_some_and(|(env, _)| self.macros.contains(env)))
            })
    }
}

// ---------------------------------------------------------------------------
// One file
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub(super) enum Kind {
    Heading {
        level: u8,
        title: String,
        /// Whitespace-normalised source of the title, for identity.
        raw: String,
    },
    Include {
        name: String,
        command: String,
    },
    Begin,
    End,
    /// The following text cannot be attributed to a section.
    Taint(Option<&'static str>),
    /// A macro that starts sections or reads files is run.
    Macro,
}

pub(super) struct Event {
    pub(super) pos: usize,
    pub(super) end: usize,
    pub(super) kind: Kind,
}

pub(super) struct Source<'a> {
    pub(super) text: &'a str,
    hidden: Vec<bool>,
    pub(super) events: Vec<Event>,
    pub(super) has_class: bool,
}

/// A readable title: no labels, command names or braces.
fn title(raw: &str) -> String {
    let b = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            let end = word_end(b, i + 1);
            if &b[i + 1..end] == b"label" {
                i = group(b, end, b'{', b'}').unwrap_or(end);
            } else if end == i + 1 {
                i += 1;
            } else {
                i = end;
            }
            continue;
        }
        if b[i] != b'{' && b[i] != b'}' {
            out.push(b[i]);
        }
        i += 1;
    }
    let text = String::from_utf8_lossy(&out);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        "(untitled)".into()
    } else {
        text
    }
}

impl<'a> Source<'a> {
    pub(super) fn parse(text: &'a str, definitions: &Definitions) -> Self {
        let lexed = lex(text, definitions);
        let code = &lexed.code;
        let mut source = Source {
            text,
            hidden: lexed.hidden,
            events: Vec::new(),
            has_class: false,
        };
        // Open conditionals, and whether each contains a heading or include.
        let mut open: Vec<bool> = Vec::new();
        let mut skip = 0;
        for (pos, end, name) in words(code, 0..code.len()) {
            if pos < skip {
                continue;
            }
            let mut push = |pos, end, kind| source.events.push(Event { pos, end, kind });
            let env = || braced(code, end);
            if let Some(d) = definition(code, name, end) {
                skip = d.end;
            } else if name == "newif" {
                skip = macro_name(code, end).map_or(end, |(_, end)| end);
            } else if conditional(name, &definitions.ifs) {
                open.push(false);
            } else if name == "else" || name == "or" {
                if open.last() == Some(&true) {
                    push(pos, end, Kind::Taint(None));
                }
            } else if name == "fi" {
                if open.pop() == Some(true) {
                    push(end, end, Kind::Taint(None));
                    if let Some(outer) = open.last_mut() {
                        *outer = true;
                    }
                }
            } else if let Some(level) = level(name) {
                let mut i = end + usize::from(code.get(end) == Some(&b'*'));
                i = skip_space(code, i);
                if let Some(after) = group(code, i, b'[', b']') {
                    i = skip_space(code, after);
                }
                // `\titleformat{\section}` names the command without making a heading.
                if code.get(i) == Some(&b'}') {
                    continue;
                }
                let range = match code.get(i) {
                    Some(b'{') => {
                        i + 1..group(code, i, b'{', b'}').map_or(line_end(code, i), |e| e - 1)
                    }
                    _ => i..i,
                };
                let range = range.start.min(range.end)..range.end;
                let raw = source.cleaned(range.start, range.end);
                let raw = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                source.events.push(Event {
                    pos,
                    end,
                    kind: Kind::Heading {
                        level,
                        title: title(&raw),
                        raw: format!("{name} {raw}"),
                    },
                });
                if let Some(top) = open.last_mut() {
                    *top = true;
                }
            } else if INCLUDES.contains(&name) {
                let i = skip_space(code, end);
                let (file, after) = if code.get(i) == Some(&b'{') {
                    braced(code, i).map_or((String::new(), end), |(f, e)| (f.to_owned(), e))
                } else {
                    let length = code[i..]
                        .iter()
                        .position(|c| c.is_ascii_whitespace() || b"\\{}".contains(c))
                        .unwrap_or(code.len() - i);
                    let file = String::from_utf8_lossy(&code[i..i + length]);
                    (file.into_owned(), i + length)
                };
                let file = file.trim_matches(|c: char| c == '"' || c.is_whitespace());
                if file.is_empty() || file.contains(['\\', '#']) {
                    push(
                        pos,
                        end,
                        Kind::Taint(Some("this include cannot be followed.")),
                    );
                } else {
                    let kind = Kind::Include {
                        name: file.to_owned(),
                        command: name.to_owned(),
                    };
                    push(pos, after, kind);
                }
                if let Some(top) = open.last_mut() {
                    *top = true;
                }
            } else if UNFOLLOWED.contains(&name) {
                push(
                    pos,
                    end,
                    Kind::Taint(Some("this include cannot be followed.")),
                );
            } else if name == "documentclass" {
                source.has_class = true;
            } else if name == "begin" || name == "end" {
                match env() {
                    Some(("document", after)) if name == "begin" => push(pos, after, Kind::Begin),
                    Some(("document", after)) => push(pos, after, Kind::End),
                    Some((env, _)) if definitions.macros.contains(env) => {
                        push(pos, end, Kind::Macro)
                    }
                    _ => {}
                }
            } else if definitions.macros.contains(name) {
                push(pos, end, Kind::Macro);
                if let Some(top) = open.last_mut() {
                    *top = true;
                }
            } else if (name.starts_with("if") || name.starts_with("If")) && name != "iff" {
                // `\ifthenelse` and friends: a heading in an argument may or may not happen.
                let (mut i, mut uncertain) = (end, false);
                while let Some(after) = group(code, skip_space(code, i), b'{', b'}') {
                    uncertain |= words(code, i..after).any(|w| structural(w.2));
                    i = after;
                }
                if uncertain {
                    push(i, i, Kind::Taint(None));
                }
                // Without arguments it is most likely a package's conditional.
                if i == end {
                    open.push(false);
                }
            }
        }
        if let Some(at) = lexed.lost {
            source.events.push(Event {
                pos: at,
                end: at,
                kind: Kind::Taint(Some("an unfinished block hides the rest of the file.")),
            });
        }
        // An unbalanced conditional may or may not have reached what follows.
        if !open.is_empty() {
            source.events.push(Event {
                pos: text.len(),
                end: text.len(),
                kind: Kind::Taint(None),
            });
        }
        source.events.sort_by_key(|e| e.pos);
        source
    }

    /// The text between two offsets with everything TeX skips turned into spaces, keeping
    /// newlines and the UTF-16 length.
    pub(super) fn cleaned(&self, from: usize, to: usize) -> String {
        let mut out = String::with_capacity(to - from);
        for (i, c) in self.text[from..to].char_indices() {
            if self.hidden[from + i] && c != '\n' {
                out.extend(std::iter::repeat_n(' ', c.len_utf16()));
            } else {
                out.push(c);
            }
        }
        out
    }
}
