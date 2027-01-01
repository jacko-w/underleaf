//! The privacy boundary: this module is the **only** source of manuscript text for AI code.
//!
//! The user picks sections, separately for each [`Use`], and only the text of those sections
//! leaves [`Visible`]. Whenever it is unclear whether a passage was selected, it is withheld.
//! Files are read through `Project::read_text`, so callers flush pending saves first.

mod latex;
mod render;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};
use texcraft_core::project::{FileNode, Project};

use crate::{err, AppState, CmdResult};
use latex::{Kind, Source};

/// Independent selections: exporting never grants AI access, and the grammar check has its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Use {
    Export,
    Ai,
    Grammar,
}

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Section {
    pub(crate) id: String,
    pub(crate) level: u8,
    pub(crate) title: String,
    pub(crate) path: String,
    pub(crate) line: usize,
}

/// A contiguous run of one file. `from` and `to` are UTF-16 offsets into the file with `\n`
/// line endings (as the editor counts them), and `text` is exactly that long.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Passage {
    pub(crate) section: String,
    pub(crate) path: String,
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) line: usize,
    pub(crate) text: String,
}

pub(crate) struct Visible {
    passages: Vec<Passage>,
    /// Whether something is left out before each passage, and after the last.
    gaps: Vec<bool>,
    trailing_gap: bool,
    /// Titles of the sections shown, by id.
    titles: HashMap<String, String>,
    /// The files the passages come from.
    sources: HashMap<String, String>,
    withheld: usize,
    /// How many sections the document has, visible or not.
    total: usize,
}

impl Visible {
    /// The selected text of the document. `narrow` can only restrict the saved selection.
    pub(crate) async fn load(
        dir: &Path,
        project: &Project,
        main: &str,
        usage: Use,
        narrow: Option<&[String]>,
    ) -> Result<Self> {
        let document = Document::read(project, main).await?;
        let selection = Selection::read(dir);
        let saved = selection.get(usage);
        let wanted = |id: &str| narrow.is_none_or(|ids| ids.iter().any(|i| i == id));
        let visible: HashSet<&str> = (0..document.sections.len())
            .filter(|&i| document.state(i, saved) == Visibility::Visible)
            .map(|i| document.sections[i].section.id.as_str())
            .filter(|id| wanted(id))
            .collect();
        let lost = saved
            .iter()
            .filter(|s| wanted(&s.id) && !visible.contains(s.id.as_str()))
            .count();
        let partial = document
            .sections
            .iter()
            .filter(|s| s.partial && visible.contains(s.section.id.as_str()))
            .count();
        // Hidden entirely, or cut short.
        let unseen = |i: usize| {
            let found = &document.sections[i];
            found.partial || !visible.contains(found.section.id.as_str())
        };
        let mut passages = Vec::new();
        let mut gaps = Vec::new();
        let mut titles = HashMap::new();
        let mut sources = HashMap::new();
        let mut gap = false;
        let mut previous = None;
        for (section, passage) in &document.pieces {
            if previous != Some(*section) {
                gap |= (previous.unwrap_or(0)..*section).any(unseen);
                previous = Some(*section);
            }
            let found = &document.sections[*section].section;
            if !visible.contains(found.id.as_str()) {
                gap = true;
                continue;
            }
            titles.insert(found.id.clone(), found.title.clone());
            if let Some(source) = document.files.get(&passage.path) {
                sources.insert(passage.path.clone(), source.clone());
            }
            gaps.push(std::mem::take(&mut gap));
            passages.push(Passage {
                section: found.id.clone(),
                ..passage.clone()
            });
        }
        gap |= (previous.unwrap_or(0)..document.sections.len()).any(unseen);
        Ok(Self {
            passages,
            gaps,
            trailing_gap: gap,
            titles,
            sources,
            withheld: lost + partial,
            total: document.sections.len(),
        })
    }

    /// One visible file, for tests of what is done with visible text.
    #[cfg(test)]
    pub(crate) fn of(path: &str, text: &str) -> Self {
        Self {
            passages: vec![Passage {
                section: "s".into(),
                path: path.into(),
                from: 0,
                to: text.encode_utf16().count(),
                line: 1,
                text: text.into(),
            }],
            gaps: vec![false],
            trailing_gap: false,
            titles: HashMap::from([("s".into(), "Sample".into())]),
            sources: HashMap::from([(path.into(), text.into())]),
            withheld: 0,
            total: 1,
        }
    }

    pub(crate) fn passages(&self) -> &[Passage] {
        &self.passages
    }

    /// The whole of a file that has a passage here, as the editor shows it. It may hold hidden
    /// text, so it is only for placing results in the editor and is never sent anywhere.
    pub(crate) fn source(&self, path: &str) -> Option<&str> {
        self.sources.get(path).map(String::as_str)
    }

    /// Selected sections that are missing, changed or only partly included.
    pub(crate) fn withheld(&self) -> usize {
        self.withheld
    }

    pub(crate) fn total(&self) -> usize {
        self.total
    }
}

// ---------------------------------------------------------------------------
// Saved selection
// ---------------------------------------------------------------------------

/// Kept in the project's history folder, outside the project, so agents cannot widen it.
const SELECTION_FILE: &str = "visibility.json";
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct Saved {
    id: String,
    /// The heading that followed when the section was selected, or `end`.
    next: String,
    /// Content fingerprint, only for sections that share their titles with another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    twin: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Selection {
    #[serde(default)]
    export: Vec<Saved>,
    #[serde(default)]
    ai: Vec<Saved>,
    #[serde(default)]
    grammar: Vec<Saved>,
}

impl Selection {
    /// A missing or unreadable file selects nothing.
    fn read(dir: &Path) -> Self {
        std::fs::read(dir.join(SELECTION_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn get(&self, usage: Use) -> &[Saved] {
        match usage {
            Use::Export => &self.export,
            Use::Ai => &self.ai,
            Use::Grammar => &self.grammar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Visibility {
    Visible,
    Hidden,
    Changed,
}

#[derive(Debug, Serialize)]
pub(crate) struct Row {
    #[serde(flatten)]
    section: Section,
    state: Visibility,
    /// The text before the first heading.
    front: bool,
    /// Never visible: it runs a macro that starts sections or includes files.
    blocked: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Outline {
    sections: Vec<Row>,
    warnings: Vec<String>,
    /// Identifies the outline the user saw, so a selection is never applied to another one.
    revision: String,
}

async fn outline(dir: &Path, project: &Project, main: &str, usage: Use) -> Result<Outline> {
    let document = Document::read(project, main).await?;
    let selection = Selection::read(dir);
    let sections = document
        .sections
        .iter()
        .enumerate()
        .map(|(i, found)| Row {
            section: found.section.clone(),
            state: document.state(i, selection.get(usage)),
            front: found.front,
            blocked: found.blocked,
        })
        .collect();
    Ok(Outline {
        sections,
        revision: document.revision(),
        warnings: document.warnings,
    })
}

/// Gives AI exactly the sections with these titles.
#[cfg(test)]
pub(crate) async fn select_titles(dir: &Path, project: &Project, main: &str, titles: &[&str]) {
    let found = outline(dir, project, main, Use::Ai).await.unwrap();
    let ids: Vec<String> = found
        .sections
        .iter()
        .filter(|row| titles.contains(&row.section.title.as_str()))
        .map(|row| row.section.id.clone())
        .collect();
    select(dir, project, main, Use::Ai, &ids, &found.revision)
        .await
        .unwrap();
}

async fn select(
    dir: &Path,
    project: &Project,
    main: &str,
    usage: Use,
    ids: &[String],
    revision: &str,
) -> Result<()> {
    let document = Document::read(project, main).await?;
    // Clearing is always safe. Anything else must refer to the outline the user saw.
    anyhow::ensure!(
        ids.is_empty() || document.revision() == revision,
        "The outline changed. Check your selection again."
    );
    let saved = document
        .sections
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.blocked && ids.contains(&s.section.id))
        .map(|(i, s)| Saved {
            id: s.section.id.clone(),
            next: document.next(i).to_owned(),
            twin: s.twin.clone(),
        })
        .collect();
    let _lock = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let mut selection = Selection::read(dir);
    match usage {
        Use::Export => selection.export = saved,
        Use::Ai => selection.ai = saved,
        Use::Grammar => selection.grammar = saved,
    }
    let temp = dir.join(".visibility.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(&selection)?)?;
    std::fs::rename(temp, dir.join(SELECTION_FILE))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// The document, flattened from the main file
// ---------------------------------------------------------------------------

/// Bounds files that include each other over and over.
const MAX_FILES: usize = 500;
const FRONT_MATTER: &str = "Front matter";

#[derive(Default)]
struct Found {
    section: Section,
    /// Path of the heading's file and the titles above and including it.
    chain: Vec<(u8, String)>,
    front: bool,
    blocked: bool,
    /// Some of its text was withheld.
    partial: bool,
    twin: Option<String>,
}

struct Document {
    sections: Vec<Found>,
    /// Section index and passage (without its id), in document order.
    pieces: Vec<(usize, Passage)>,
    /// Every file read, by path.
    files: HashMap<String, String>,
    warnings: Vec<String>,
}

impl Document {
    async fn read(project: &Project, main: &str) -> Result<Self> {
        let path = project.relative(&project.resolve(main)?);
        let text = read(project, &path)
            .await
            .context("cannot read the main document")?;
        let definitions = latex::Definitions::scan(&definition_sources(project)?);
        let mut walker = Walker {
            project,
            main_dir: parent(&path).to_owned(),
            definitions,
            sections: vec![Found {
                section: Section {
                    title: FRONT_MATTER.into(),
                    path: path.clone(),
                    line: 1,
                    ..Section::default()
                },
                front: true,
                ..Found::default()
            }],
            pieces: Vec::new(),
            warnings: Vec::new(),
            chain: Vec::new(),
            sources: HashMap::new(),
            open: Vec::new(),
            files: 0,
            tainted: false,
            started: false,
            ended: false,
        };
        walker.walk(path, text, Mode::Main).await;
        if !walker.started {
            walker
                .warnings
                .push("The main document has no \\begin{document}.".into());
        }
        Ok(walker.finish())
    }

    fn next(&self, i: usize) -> &str {
        self.sections
            .get(i + 1)
            .map_or("end", |s| s.section.id.as_str())
    }

    fn state(&self, i: usize, saved: &[Saved]) -> Visibility {
        let found = &self.sections[i];
        if found.blocked {
            return Visibility::Hidden;
        }
        match saved.iter().find(|s| s.id == found.section.id) {
            None => Visibility::Hidden,
            Some(s) if s.next == self.next(i) && s.twin == found.twin => Visibility::Visible,
            Some(_) => Visibility::Changed,
        }
    }

    fn revision(&self) -> String {
        hash(
            &self
                .sections
                .iter()
                .map(|s| (&s.section.id, s.blocked, &s.twin))
                .collect::<Vec<_>>(),
        )
    }
}

fn hash(value: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(value).expect("serialisable");
    format!("{:x}", Sha256::digest(bytes))
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// A file with the line endings the editor uses.
async fn read(project: &Project, path: &str) -> Result<String> {
    let text = project.read_text(path).await?;
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Every project file that may define macros.
fn definition_sources(project: &Project) -> Result<Vec<String>> {
    fn visit(nodes: &[FileNode], project: &Project, out: &mut Vec<String>) -> Result<()> {
        for node in nodes {
            if let Some(children) = &node.children {
                visit(children, project, out)?;
                continue;
            }
            let name = node.name.to_ascii_lowercase();
            if ![".tex", ".sty", ".cls", ".ltx", ".def"]
                .iter()
                .any(|e| name.ends_with(e))
            {
                continue;
            }
            let path: PathBuf = match project.resolve(&node.path) {
                Ok(path) if path.is_file() => path,
                _ => continue,
            };
            // Old style files are not always UTF-8; their commands still are ASCII.
            let bytes = std::fs::read(path)?;
            out.push(String::from_utf8_lossy(&bytes).replace('\r', "\n"));
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(&project.tree(&[])?, project, &mut out)?;
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Main,
    Input,
    Subfile,
}

struct Walker<'a> {
    project: &'a Project,
    main_dir: String,
    definitions: latex::Definitions,
    sections: Vec<Found>,
    pieces: Vec<(usize, Passage)>,
    warnings: Vec<String>,
    chain: Vec<(u8, String)>,
    sources: HashMap<String, String>,
    /// Files being walked, to stop include cycles.
    open: Vec<String>,
    files: usize,
    /// The current section is uncertain until the next heading.
    tainted: bool,
    started: bool,
    ended: bool,
}

/// Position in a file, advanced as passages are cut from it.
#[derive(Default)]
struct At {
    byte: usize,
    utf16: usize,
    line: usize,
}

impl At {
    fn advance(&mut self, text: &str, to: usize) {
        let skipped = &text[self.byte..to];
        self.utf16 += skipped.encode_utf16().count();
        self.line += skipped.bytes().filter(|&b| b == b'\n').count();
        self.byte = to;
    }
}

impl Walker<'_> {
    fn walk<'a>(
        &'a mut self,
        path: String,
        text: String,
        mode: Mode,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let source = Source::parse(&text, &self.definitions);
            let has_body = source.events.iter().any(|e| e.kind == Kind::Begin);
            // A file with its own preamble (a subfile) only contributes its body.
            let body_only =
                mode == Mode::Main || (has_body && (mode == Mode::Subfile || source.has_class));
            let mut active = !body_only;
            let mut cursor = 0;
            let mut at = At {
                line: 1,
                ..At::default()
            };
            self.sources.insert(path.clone(), text.clone());
            self.open.push(path.clone());
            for event in &source.events {
                if self.ended {
                    break;
                }
                if !active {
                    if event.kind == Kind::Begin {
                        active = true;
                        cursor = event.end;
                        if mode == Mode::Main {
                            self.started = true;
                            at.advance(&text, event.pos);
                            self.sections[0].section.line = at.line;
                        }
                    }
                    continue;
                }
                match &event.kind {
                    Kind::Heading { level, title, raw } => {
                        self.flush(&path, &source, &mut at, cursor, event.pos);
                        cursor = event.pos;
                        at.advance(&text, cursor);
                        self.tainted = false;
                        while self.chain.last().is_some_and(|(l, _)| l >= level) {
                            self.chain.pop();
                        }
                        self.chain.push((*level, raw.clone()));
                        self.sections.push(Found {
                            section: Section {
                                level: *level,
                                title: title.clone(),
                                path: path.clone(),
                                line: at.line,
                                id: String::new(),
                            },
                            chain: self.chain.clone(),
                            ..Found::default()
                        });
                    }
                    Kind::Include { name, command } => {
                        self.flush(&path, &source, &mut at, cursor, event.pos);
                        cursor = event.end;
                        at.advance(&text, event.pos);
                        let line = at.line;
                        self.include(&path, name, command, line).await;
                    }
                    Kind::Taint(reason) => {
                        self.flush(&path, &source, &mut at, cursor, event.pos);
                        cursor = event.pos;
                        self.tainted = true;
                        if let Some(reason) = reason {
                            at.advance(&text, cursor);
                            self.warnings.push(format!(
                                "{path}, line {}: {reason} Text up to the next heading is withheld.",
                                at.line
                            ));
                        }
                    }
                    Kind::Macro => {
                        let current = self.sections.last_mut().expect("front matter");
                        current.blocked = true;
                    }
                    Kind::End => {
                        self.flush(&path, &source, &mut at, cursor, event.pos);
                        cursor = text.len();
                        active = false;
                        // In a file without its own preamble this ends the whole document.
                        if !body_only || mode == Mode::Main {
                            self.ended = true;
                        }
                        break;
                    }
                    Kind::Begin => {}
                }
            }
            if active && !self.ended {
                self.flush(&path, &source, &mut at, cursor, text.len());
            }
            self.open.pop();
        })
    }

    fn flush(&mut self, path: &str, source: &Source, at: &mut At, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let text = source.cleaned(from, to);
        if text.trim().is_empty() {
            return;
        }
        let section = self.sections.len() - 1;
        if self.tainted {
            self.sections[section].partial = true;
            return;
        }
        at.advance(source.text, from);
        self.pieces.push((
            section,
            Passage {
                section: String::new(),
                path: path.to_owned(),
                from: at.utf16,
                to: at.utf16 + text.encode_utf16().count(),
                line: at.line,
                text,
            },
        ));
    }

    async fn include(&mut self, from: &str, name: &str, command: &str, line: usize) {
        let problem = match self.find(from, name, command).await {
            Some((path, _)) if self.open.contains(&path) => {
                self.warnings
                    .push(format!("{from}, line {line}: files include each other."));
                return;
            }
            Some(_) if self.files >= MAX_FILES => "too many included files.",
            Some((path, text)) => {
                self.files += 1;
                let mode = if command.starts_with("subfile") {
                    Mode::Subfile
                } else {
                    Mode::Input
                };
                self.walk(path, text, mode).await;
                return;
            }
            None => "an included file could not be read.",
        };
        self.tainted = true;
        self.warnings.push(format!(
            "{from}, line {line}: {problem} Text up to the next heading is withheld."
        ));
    }

    /// TeX resolves against the main document's folder; the including file's is a fallback.
    async fn find(&self, from: &str, name: &str, command: &str) -> Option<(String, String)> {
        let names = if name.ends_with(".tex") {
            vec![name.to_owned()]
        } else if command == "input" || command == "subfile" {
            vec![format!("{name}.tex"), name.to_owned()]
        } else {
            vec![format!("{name}.tex")]
        };
        for dir in [self.main_dir.as_str(), parent(from)] {
            for name in &names {
                let candidate = if dir.is_empty() {
                    name.clone()
                } else {
                    format!("{dir}/{name}")
                };
                let Ok(resolved) = self.project.resolve(&candidate) else {
                    continue;
                };
                if resolved.is_file() {
                    let path = self.project.relative(&resolved);
                    let text = read(self.project, &path).await.ok()?;
                    return Some((path, text));
                }
            }
        }
        None
    }

    /// Drops an empty front matter and gives every section its identity.
    fn finish(mut self) -> Document {
        let front = &self.sections[0];
        let empty = !front.blocked && !front.partial && !self.pieces.iter().any(|(s, _)| *s == 0);
        if empty {
            self.sections.remove(0);
            for (section, _) in &mut self.pieces {
                *section -= 1;
            }
        }
        let key = |s: &Found| hash(&(&s.section.path, s.front, &s.chain));
        let mut count: HashMap<String, usize> = HashMap::new();
        for found in &self.sections {
            *count.entry(key(found)).or_default() += 1;
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (i, found) in self.sections.iter_mut().enumerate() {
            let key = key(found);
            let ordinal = seen.entry(key.clone()).or_default();
            *ordinal += 1;
            found.section.id = hash(&(&key, *ordinal, count[&key]));
            // Twins cannot be told apart once reordered, so any edit needs a new selection.
            if count[&key] > 1 {
                let text: Vec<&str> = self
                    .pieces
                    .iter()
                    .filter(|(s, _)| *s == i)
                    .map(|(_, p)| p.text.as_str())
                    .collect();
                found.twin = Some(hash(&text));
            }
        }
        Document {
            sections: self.sections,
            pieces: self.pieces,
            files: self.sources,
            warnings: self.warnings,
        }
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// The open project, its history folder and its main document.
pub(crate) fn context(app: &AppHandle, state: &AppState) -> CmdResult<(PathBuf, Project, String)> {
    let project = state.project()?;
    let history = crate::backups::History::open(app, project.root()).map_err(err)?;
    let main = project.main_document().ok_or("No main document")?;
    Ok((history.dir, project, main))
}

#[tauri::command]
pub(crate) async fn visibility_outline(
    app: AppHandle,
    state: State<'_, AppState>,
    r#use: Use,
) -> CmdResult<Outline> {
    let (dir, project, main) = context(&app, &state)?;
    outline(&dir, &project, &main, r#use).await.map_err(err)
}

#[tauri::command]
pub(crate) async fn set_visibility(
    app: AppHandle,
    state: State<'_, AppState>,
    r#use: Use,
    ids: Vec<String>,
    revision: String,
) -> CmdResult<()> {
    let (dir, project, main) = context(&app, &state)?;
    let saved = select(&dir, &project, &main, r#use, &ids, &revision).await;
    // What AI may read has changed: nothing built from the old selection may be sent.
    match r#use {
        Use::Export => {}
        Use::Ai => crate::ai::selection_changed(saved.is_ok().then_some(ids.as_slice())),
        Use::Grammar => crate::ai::grammar_selection_changed(),
    }
    saved.map_err(err)
}

#[derive(Serialize)]
pub(crate) struct ExportPassages {
    passages: Vec<Passage>,
    withheld: usize,
}

#[tauri::command]
pub(crate) async fn export_passages(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<ExportPassages> {
    let (dir, project, main) = context(&app, &state)?;
    let visible = Visible::load(&dir, &project, &main, Use::Export, None)
        .await
        .map_err(err)?;
    Ok(ExportPassages {
        passages: visible.passages().to_vec(),
        withheld: visible.withheld(),
    })
}
