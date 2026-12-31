//! The read-only tools Claude Code may call, answered inside Underleaf: there is no server
//! process, socket or file. Each call is checked against the scope of its conversation, and
//! nothing here can write.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::Serialize;
use serde_json::{json, Value};
use texcraft_core::project::Project;

use super::chat::{Event, Sink};
use super::process::Error;
use super::scope::{self, Guard, Refused};
use crate::visibility::{Use, Visible};

/// The only server Claude Code is given, and what it must report it as.
pub(crate) const SERVER: &str = "underleaf";
pub(crate) const CONFIG: &str = r#"{"mcpServers":{"underleaf":{"type":"sdk","name":"underleaf"}}}"#;
/// The tools as the server names them.
pub(crate) const NAMES: [&str; 4] = ["read_section", "list_files", "search_files", "read_file"];
/// The tools as Claude Code names them.
pub(crate) const ALLOWED: [&str; 4] = [
    "mcp__underleaf__read_section",
    "mcp__underleaf__list_files",
    "mcp__underleaf__search_files",
    "mcp__underleaf__read_file",
];

/// Claude Code writes larger results to its own folder.
const MAX_RESULT: usize = 16_000;
/// Calls and characters of results for one question.
const MAX_CALLS: usize = 20;
const MAX_RESULTS: usize = 120_000;
/// A process that keeps calling is stopped on this call.
const STOP_AT: usize = 25;
/// Characters sent and received in one conversation.
pub(crate) const MAX_TOTAL: usize = 400_000;
const MAX_PATHS: usize = 200;
const MAX_MATCHES: usize = 50;
const MATCH_LENGTH: usize = 200;
/// How much one search reads.
const MAX_SEARCHED: u64 = 20 * 1024 * 1024;
/// Room kept for saying where a result was cut.
const NOTE: usize = 160;
const LIMIT: &str = "Limit reached; answer with what you have.";

pub(crate) type Call<'a> = Pin<Box<dyn Future<Output = Result<Output, Error>> + Send + 'a>>;

/// Whatever answers the calls. An error stops the process.
pub(crate) trait Tools: Send {
    fn call<'a>(&'a mut self, name: &'a str, arguments: &'a Value) -> Call<'a>;
}

/// For requests without tools: any call is an error.
pub(crate) struct NoTools;

impl Tools for NoTools {
    fn call<'a>(&'a mut self, _: &'a str, _: &'a Value) -> Call<'a> {
        Box::pin(async { Err(Error::Tools) })
    }
}

/// Answers calls that arrive after the author pressed Stop, without reading anything.
pub(crate) struct Stopped;

impl Tools for Stopped {
    fn call<'a>(&'a mut self, _: &'a str, _: &'a Value) -> Call<'a> {
        Box::pin(async {
            Ok(Output {
                text: "Stopped.".into(),
                is_error: true,
            })
        })
    }
}

#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) text: String,
    pub(crate) is_error: bool,
}

pub(crate) fn definitions() -> Value {
    let string = |description: &str| json!({ "type": "string", "description": description });
    let line =
        |description: &str| json!({ "type": "integer", "minimum": 1, "description": description });
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        })
    };
    let folder = string("The folder's id, such as f1.");
    json!([
        tool(
            NAMES[0],
            "Read one manuscript section the author made visible.",
            json!({
                "id": string("The section's id, such as s1."),
                "from": line("First line to return, to continue a section that was cut."),
            }),
            &["id"],
        ),
        tool(
            NAMES[1],
            "List readable files in an approved folder.",
            json!({
                "folder": folder,
                "contains": string("Only paths containing this."),
            }),
            &["folder"],
        ),
        tool(
            NAMES[2],
            "Find lines containing this exact text in an approved folder.",
            json!({
                "folder": folder,
                "text": string("Matched literally."),
            }),
            &["folder", "text"],
        ),
        tool(
            NAMES[3],
            "Read lines of one file in an approved folder.",
            json!({
                "folder": folder,
                "path": string("Relative to the folder."),
                "from": line("First line."),
                "to": line("Last line. At most 400 lines are returned."),
            }),
            &["folder", "path", "from", "to"],
        ),
    ])
}

/// The reply to one JSON-RPC message from Claude Code.
pub(crate) async fn answer(message: &Value, tools: &mut dyn Tools) -> Result<Value, Error> {
    let method = message["method"].as_str().ok_or(Error::Failed)?;
    // A notification has no id, but the control request around it still needs a reply.
    let id = match &message["id"] {
        Value::Null => json!(0),
        id => id.clone(),
    };
    let result = match method {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": "1" },
        }),
        "notifications/initialized" => json!({}),
        "tools/list" => json!({ "tools": definitions() }),
        "tools/call" => {
            let name = message["params"]["name"].as_str().ok_or(Error::Tools)?;
            if !NAMES.contains(&name) {
                return Err(Error::Tools);
            }
            let output = tools.call(name, &message["params"]["arguments"]).await?;
            json!({
                "content": [{ "type": "text", "text": output.text }],
                "isError": output.is_error,
            })
        }
        _ => {
            return Ok(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found" },
            }))
        }
    };
    Ok(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

// ---------------------------------------------------------------------------
// What a conversation may read
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Folder {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
}

/// Fixed when a message is sent. It only ever grows within one conversation.
#[derive(Clone)]
pub(crate) struct Scope {
    /// The project's history folder, which holds the saved selection and the approved folders.
    pub(crate) history: PathBuf,
    pub(crate) project: Project,
    pub(crate) main: String,
    pub(crate) guard: Guard,
    /// The id Claude is given and the section's own id.
    pub(crate) sections: Vec<(String, String)>,
    pub(crate) folders: Vec<Folder>,
    /// How many of those sections were cut short when they were granted.
    pub(crate) withheld: usize,
}

impl Scope {
    pub(crate) fn section_ids(&self) -> Vec<String> {
        self.sections.iter().map(|(_, id)| id.clone()).collect()
    }

    /// The visible text of the granted sections, or `None` if anything granted, a folder
    /// included, may no longer be read.
    pub(crate) async fn current(&self) -> Option<Visible> {
        let approved = scope::approved(&self.history);
        if !self.folders.iter().all(|f| {
            approved.iter().any(|a| a.id == f.id && a.path == f.path) && self.guard.usable(&f.path)
        }) {
            return None;
        }
        let ids = self.section_ids();
        let visible = Visible::load(
            &self.history,
            &self.project,
            &self.main,
            Use::Ai,
            Some(&ids),
        )
        .await
        .ok()?;
        let found = visible.sections();
        (visible.withheld() <= self.withheld
            && ids.iter().all(|id| found.iter().any(|s| s.0 == *id)))
        .then_some(visible)
    }
}

/// What has been put in front of Claude in this conversation, to check its citations against.
#[derive(Debug, Default, Clone)]
pub(crate) struct Seen {
    pub(crate) lines: Vec<Lines>,
    /// Sections read, by title, with where each starts.
    pub(crate) sections: Vec<(String, String, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lines {
    /// The folder's id and name, or `None` for a manuscript file.
    pub(crate) folder: Option<(String, String)>,
    pub(crate) path: String,
    pub(crate) from: usize,
    pub(crate) to: usize,
}

impl Seen {
    fn add(&mut self, folder: &Folder, path: &str, from: usize, to: usize) {
        self.lines.push(Lines {
            folder: Some((folder.id.clone(), folder.name.clone())),
            path: path.to_owned(),
            from,
            to,
        });
    }
}

/// Where a row or a citation leads.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Target {
    /// A place in the manuscript.
    Source { path: String, line: usize },
    File {
        folder: String,
        path: String,
        from: usize,
        to: usize,
    },
}

// ---------------------------------------------------------------------------
// Answering calls
// ---------------------------------------------------------------------------

/// Cuts a list of numbered lines to `cap` characters. Returns the text and how many whole
/// lines of it are there.
fn fit(header: &str, lines: &[String], first: usize, cap: usize) -> (String, usize) {
    let mut out = header.to_owned();
    let mut length = out.chars().count();
    let room = cap.saturating_sub(NOTE);
    let last = (first + lines.len()).saturating_sub(1);
    for (i, line) in lines.iter().enumerate() {
        let number = first + i;
        let size = line.chars().count() + 1;
        if length + size > room {
            if i == 0 {
                out.push('\n');
                out.extend(line.chars().take(room.saturating_sub(length + 1)));
                let next = number + 1;
                out.push_str(&match next <= last {
                    true => format!("\nLine {number} was cut. Lines {next}–{last} remain."),
                    false => format!("\nLine {number} was cut."),
                });
            } else {
                out.push_str(&format!(
                    "\nCut at line {}. Lines {number}–{last} remain.",
                    number - 1
                ));
            }
            return (out, i);
        }
        out.push('\n');
        out.push_str(line);
        length += size;
    }
    (out, lines.len())
}

/// A short, one-line form of something Claude wrote, for the list of calls.
fn shown(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(100)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub(crate) struct Reader {
    pub(crate) scope: Scope,
    pub(crate) seen: Seen,
    pub(crate) events: Sink,
    calls: usize,
    results: usize,
    /// Characters of the whole conversation so far, results included.
    pub(crate) total: usize,
}

/// A row for the conversation, the result and whether it was refused.
struct Answered {
    label: String,
    target: Option<Target>,
    text: Result<String, &'static str>,
}

impl Reader {
    pub(crate) fn new(scope: Scope, events: Sink) -> Self {
        Self {
            scope,
            seen: Seen::default(),
            events,
            calls: 0,
            results: 0,
            total: 0,
        }
    }

    /// The limits on calls and results are for each question.
    pub(crate) fn new_question(&mut self) {
        self.calls = 0;
        self.results = 0;
    }

    fn folder(&self, id: &Value) -> Option<Folder> {
        let id = id.as_str()?;
        self.scope.folders.iter().find(|f| f.id == id).cloned()
    }

    fn room(&self) -> usize {
        MAX_RESULT
            .min(MAX_RESULTS.saturating_sub(self.results))
            .min(MAX_TOTAL.saturating_sub(self.total))
    }

    fn row(&self, label: String, refused: bool, target: Option<Target>) {
        (self.events)(Event::Read {
            label,
            refused,
            target,
        });
    }

    async fn read_section(&mut self, visible: &Visible, arguments: &Value) -> Answered {
        let id = arguments["id"].as_str().and_then(|alias| {
            let found = self.scope.sections.iter().find(|(a, _)| a == alias)?;
            Some(found.1.clone())
        });
        let section = id.and_then(|id| {
            let found = visible.sections().into_iter().find(|s| s.0 == id)?;
            Some((visible.render_section(&id)?, found))
        });
        let Some((body, (_, title, path, line))) = section else {
            return Answered {
                label: "Read a section".into(),
                target: None,
                text: Err(Refused::Unavailable.message()),
            };
        };
        let lines: Vec<String> = body.lines().map(str::to_owned).collect();
        let from = arguments["from"].as_u64().unwrap_or(1).max(1) as usize;
        let text = if from > lines.len() {
            Err(Refused::Unavailable.message())
        } else {
            let header = format!(
                "This section has {} lines; shown from line {from}.",
                lines.len()
            );
            let (text, _) = fit(&header, &lines[from - 1..], from, self.room());
            self.seen.sections.push((title.clone(), path.clone(), line));
            Ok(text)
        };
        Answered {
            label: format!("Read section {title}"),
            target: Some(Target::Source { path, line }),
            text,
        }
    }

    async fn list_files(&mut self, arguments: &Value) -> Answered {
        let contains = shown(&arguments["contains"]);
        let Some(folder) = self.folder(&arguments["folder"]) else {
            return Answered {
                label: "List files".into(),
                target: None,
                text: Err(Refused::Unavailable.message()),
            };
        };
        let label = match contains.is_empty() {
            true => format!("Listed files in {}", folder.name),
            false => format!("Listed files in {} matching `{contains}`", folder.name),
        };
        let wanted = arguments["contains"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase();
        let guard = self.scope.guard.clone();
        let entries = tokio::task::spawn_blocking(move || scope::list(&guard, &folder.path))
            .await
            .unwrap_or_default();
        let found: Vec<_> = entries
            .iter()
            .filter(|e| e.path.to_lowercase().contains(&wanted))
            .collect();
        let mut header = format!("{} files.", found.len());
        if found.len() > MAX_PATHS {
            header = format!(
                "The first {MAX_PATHS} of {} files. Use contains to narrow the list.",
                found.len()
            );
        }
        let lines: Vec<String> = found
            .iter()
            .take(MAX_PATHS)
            .map(|e| format!("{} ({} bytes)", e.path, e.size))
            .collect();
        Answered {
            label,
            target: None,
            text: Ok(fit(&header, &lines, 1, self.room()).0),
        }
    }

    async fn search_files(&mut self, arguments: &Value) -> Answered {
        let wanted = arguments["text"].as_str().unwrap_or_default().to_owned();
        let folder = self.folder(&arguments["folder"]);
        let usable =
            !wanted.is_empty() && wanted.chars().count() <= MATCH_LENGTH && !wanted.contains('\n');
        let (Some(folder), true) = (folder, usable) else {
            return Answered {
                label: "Search files".into(),
                target: None,
                text: Err(Refused::Unavailable.message()),
            };
        };
        let label = format!(
            "Searched {} for `{}`",
            folder.name,
            shown(&arguments["text"])
        );
        let guard = self.scope.guard.clone();
        let path = folder.path.clone();
        let (matches, stopped) =
            tokio::task::spawn_blocking(move || search(&guard, &path, &wanted))
                .await
                .unwrap_or_default();
        let mut header = format!("{} matching lines.", matches.len());
        if stopped {
            header.push_str(" The search stopped early: there may be more.");
        }
        let lines: Vec<String> = matches
            .iter()
            .map(|m| format!("{}:{}: {}", m.path, m.line, m.text))
            .collect();
        let (text, shown) = fit(&header, &lines, 1, self.room());
        for found in matches.iter().take(shown).filter(|m| m.whole) {
            self.seen.add(&folder, &found.path, found.line, found.line);
        }
        Answered {
            label,
            target: None,
            text: Ok(text),
        }
    }

    async fn read_file(&mut self, arguments: &Value) -> Answered {
        let path = shown(&arguments["path"]);
        let refused = |label: String, why: &'static str| Answered {
            label,
            target: None,
            text: Err(why),
        };
        let number = |name: &str| arguments[name].as_u64().map(|n| n as usize);
        let (Some(folder), Some(relative), Some(from), Some(to)) = (
            self.folder(&arguments["folder"]),
            arguments["path"].as_str(),
            number("from"),
            number("to"),
        ) else {
            return refused(format!("Read `{path}`"), Refused::Unavailable.message());
        };
        let excerpt = match scope::read(&self.scope.guard, &folder.path, relative, from, to) {
            Ok(excerpt) => excerpt,
            Err(why) => return refused(format!("Read `{path}`"), why.message()),
        };
        let header = format!(
            "{}, lines {}–{} of {}. Revision: {}.",
            excerpt.path,
            excerpt.from,
            excerpt.to,
            excerpt.total,
            scope::revision(&folder.path),
        );
        let lines: Vec<String> = excerpt
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{}: {line}", excerpt.from + i))
            .collect();
        let (text, whole) = fit(&header, &lines, excerpt.from, self.room());
        if whole > 0 {
            self.seen
                .add(&folder, relative, excerpt.from, excerpt.from + whole - 1);
        }
        Answered {
            label: format!("Read `{path}` {}–{}", excerpt.from, excerpt.to),
            target: Some(Target::File {
                folder: folder.id,
                path: relative.to_owned(),
                from: excerpt.from,
                to: excerpt.to,
            }),
            text: Ok(text),
        }
    }

    async fn run(&mut self, name: &str, arguments: &Value) -> Result<Output, Error> {
        self.calls += 1;
        if self.calls >= STOP_AT {
            return Err(Error::Limit);
        }
        // Checked on every call, whatever was true when the message was sent.
        let visible = self.scope.current().await.ok_or(Error::Narrowed)?;
        if self.calls > MAX_CALLS || self.room() <= NOTE * 2 {
            self.row(format!("Limit reached: {name}"), true, None);
            return Ok(Output {
                text: LIMIT.into(),
                is_error: true,
            });
        }
        let answered = match name {
            "read_section" => self.read_section(&visible, arguments).await,
            "list_files" => self.list_files(arguments).await,
            "search_files" => self.search_files(arguments).await,
            "read_file" => self.read_file(arguments).await,
            _ => return Err(Error::Tools),
        };
        // And again, in case the selection changed while the files were read.
        self.scope.current().await.ok_or(Error::Narrowed)?;
        let (text, is_error) = match answered.text {
            Ok(text) => (text, false),
            Err(why) => (why.to_owned(), true),
        };
        let label = match is_error {
            true => format!("Refused: {}", answered.label),
            false => answered.label,
        };
        self.row(label, is_error, answered.target.filter(|_| !is_error));
        let length = text.chars().count();
        self.results += length;
        self.total += length;
        Ok(Output { text, is_error })
    }
}

impl Tools for Reader {
    fn call<'a>(&'a mut self, name: &'a str, arguments: &'a Value) -> Call<'a> {
        Box::pin(self.run(name, arguments))
    }
}

struct Match {
    path: String,
    line: usize,
    text: String,
    /// The whole line is shown.
    whole: bool,
}

/// Literal matches under the same rules as reading, and whether it gave up before the end.
fn search(guard: &Guard, folder: &std::path::Path, wanted: &str) -> (Vec<Match>, bool) {
    let mut matches = Vec::new();
    let mut read = 0;
    for entry in scope::list(guard, folder) {
        read += entry.size;
        if read > MAX_SEARCHED {
            return (matches, true);
        }
        // A file that holds a key is passed over like any other that cannot be read.
        let Ok(text) = scope::text(guard, folder, &entry.path) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if !line.contains(wanted) {
                continue;
            }
            if matches.len() == MAX_MATCHES {
                return (matches, true);
            }
            let cut: String = line.chars().take(MATCH_LENGTH).collect();
            matches.push(Match {
                path: entry.path.clone(),
                line: i + 1,
                whole: cut.len() == line.len(),
                text: cut,
            });
        }
    }
    (matches, false)
}
