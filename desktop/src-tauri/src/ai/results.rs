//! Links from the manuscript to values in results files, and reading those values. Underleaf
//! reads every result itself: none is ever sent to Claude. A link names one file, and no other
//! or newer one is ever read in its place.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};
use texcraft_core::project::{FileNode, Project};

use super::netcdf::{Described, Ends, Ncks};
use super::scope::{self, Guard};
use crate::backups::History;
use crate::{err, AppState, CmdResult};

const LINKS_FILE: &str = "results.json";
/// The largest file read here. NetCDF files are read by `ncks`, a selection at a time.
const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_IMAGE: u64 = 100 * 1024 * 1024;
const MAX_LINKS: usize = 200;
const MAX_TEXT: usize = 200;
const IMAGES: [&str; 6] = ["png", "jpg", "jpeg", "pdf", "eps", "svg"];
const NOT_AVAILABLE: &str = "The results file is not available.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Statistic {
    Value,
    Mean,
    Min,
    Max,
}

impl Statistic {
    fn name(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Mean => "mean",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Select {
    Table {
        filters: Vec<(String, String)>,
        column: String,
        statistic: Statistic,
    },
    Json {
        pointer: String,
    },
    NetCdf {
        variable: String,
        /// Dimension, first index and last index.
        ranges: Vec<(String, u64, u64)>,
        statistic: Statistic,
    },
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResultLink {
    #[serde(default)]
    pub(crate) id: String,
    pub(crate) name: String,
    /// The label of the figure that shows it.
    pub(crate) figure: Option<String>,
    /// The project file that figure includes.
    pub(crate) image: Option<String>,
    /// An approved folder, or `None` for the project.
    pub(crate) folder: Option<String>,
    pub(crate) path: String,
    pub(crate) select: Select,
    #[serde(default)]
    pub(crate) units: String,
    #[serde(default = "one")]
    pub(crate) scale: f64,
    /// Which analysis run made the file, in the author's words.
    #[serde(default)]
    pub(crate) run: String,
    #[serde(default)]
    pub(crate) source_hash: String,
    #[serde(default)]
    pub(crate) image_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Reading {
    pub(crate) value: f64,
    /// How many numbers it was made from, and how many selected ones were missing.
    pub(crate) rows: usize,
    pub(crate) missing: usize,
    #[serde(skip)]
    pub(crate) hash: String,
}

/// What reading a result needs.
#[derive(Clone)]
pub(crate) struct Sources {
    pub(super) project: Project,
    pub(super) history: PathBuf,
    pub(super) guard: Guard,
    pub(super) ncks: Ncks,
}

fn netcdf_name(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".nc", ".nc4", ".cdf"].iter().any(|e| path.ends_with(e))
}

fn limit(path: &str) -> u64 {
    if netcdf_name(path) {
        u64::MAX
    } else {
        MAX_FILE
    }
}

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

/// Comma or tab separated text with a header row and fields that may be quoted.
fn table(text: &str, delimiter: char) -> Result<Table, String> {
    let bad_quote = "The table has a misplaced or unclosed quote.";
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    // Whether the field began with a quote, and whether that quote is still open.
    let (mut quoted, mut open) = (false, false);
    loop {
        let c = chars.next();
        if open {
            match c {
                Some('"') if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                Some('"') => open = false,
                Some(c) => field.push(c),
                None => return Err(bad_quote.into()),
            }
            continue;
        }
        match c {
            Some('"') if field.is_empty() && !quoted => (quoted, open) = (true, true),
            Some(c) if c == delimiter => {
                row.push(std::mem::take(&mut field));
                quoted = false;
            }
            Some('\r') if chars.peek() == Some(&'\n') => {}
            Some('\n') | None => {
                let blank = row.is_empty() && field.is_empty() && !quoted;
                if !blank {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                } else if c.is_some() {
                    // Kept for now: only trailing blank lines are harmless.
                    rows.push(Vec::new());
                }
                quoted = false;
                if c.is_none() {
                    break;
                }
            }
            Some('"') => return Err(bad_quote.into()),
            Some(_) if quoted => return Err(bad_quote.into()),
            Some(c) => field.push(c),
        }
    }
    while rows.last().is_some_and(Vec::is_empty) {
        rows.pop();
    }
    if rows.is_empty() {
        return Err("The table is empty.".into());
    }
    let header = rows.remove(0);
    for (i, name) in header.iter().enumerate() {
        if header[..i].contains(name) {
            return Err("Two columns have the same name.".into());
        }
    }
    if let Some(at) = rows.iter().position(|r| r.len() != header.len()) {
        return Err(format!(
            "Row {} does not have {} fields.",
            at + 2,
            header.len()
        ));
    }
    Ok(Table { header, rows })
}

/// One number from a selection of numbers.
fn statistic(of: Statistic, values: &[f64], selected: &str) -> Result<f64, String> {
    if of == Statistic::Value {
        return match values {
            [value] => Ok(*value),
            _ => Err(format!(
                "A single value needs exactly one {selected}, and {} were selected.",
                values.len()
            )),
        };
    }
    if values.is_empty() {
        return Err(format!("No {selected} was selected."));
    }
    Ok(match of {
        Statistic::Mean => values.iter().sum::<f64>() / values.len() as f64,
        Statistic::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
        _ => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

fn from_table(
    table: &Table,
    filters: &[(String, String)],
    column: &str,
    of: Statistic,
) -> Result<(f64, usize), String> {
    let find = |name: &str| {
        table
            .header
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("There is no column called {name}."))
    };
    let target = find(column)?;
    let filters = filters
        .iter()
        .map(|(name, value)| Ok((find(name)?, value.trim())))
        .collect::<Result<Vec<_>, String>>()?;
    let values = table
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| filters.iter().all(|&(i, value)| row[i].trim() == value))
        .map(|(at, row)| {
            row[target]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("Row {} of {column} is blank or not a number.", at + 2))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((statistic(of, &values, "row")?, values.len()))
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

impl Sources {
    /// Where the file of a link is, after every check.
    fn file(&self, folder: Option<&str>, path: &str) -> Result<PathBuf, String> {
        let found = match folder {
            None => project_file(&self.project, path),
            Some(folder) => scope::approved(&self.history)
                .into_iter()
                .find(|f| f.path.to_str() == Some(folder))
                .and_then(|f| scope::results_file(&self.guard, &f.path, path, limit(path))),
        };
        found
            .filter(|p| p.metadata().is_ok_and(|m| m.len() <= limit(path)))
            .ok_or_else(|| NOT_AVAILABLE.into())
    }

    /// The text of a CSV, TSV or JSON file.
    fn text(&self, file: &Path) -> Result<String, String> {
        let bytes = std::fs::read(file).map_err(|_| NOT_AVAILABLE)?;
        let text = String::from_utf8(bytes).map_err(|_| "The results file is not UTF-8 text.")?;
        if scope::holds_secret(&text) {
            return Err("The results file may contain a secret.".into());
        }
        Ok(text)
    }

    /// The value a link points at now.
    pub(crate) async fn read(&self, link: &ResultLink) -> Result<Reading, String> {
        let file = self.file(link.folder.as_deref(), &link.path)?;
        let lower = link.path.to_ascii_lowercase();
        let (value, rows, missing, hash) = match &link.select {
            Select::NetCdf {
                variable,
                ranges,
                statistic: of,
            } if netcdf_name(&lower) => {
                let (header, mut printed) = self.ncks.header(&file).await?;
                let (values, output) = self.ncks.values(&file, &header, variable, ranges).await?;
                printed.extend(output);
                let present: Vec<f64> = values.iter().flatten().copied().collect();
                let missing = values.len() - present.len();
                let value = statistic(*of, &present, "non-missing value")?;
                (value, present.len(), missing, hex(&printed))
            }
            Select::Table {
                filters,
                column,
                statistic: of,
            } if lower.ends_with(".csv") || lower.ends_with(".tsv") => {
                let text = self.text(&file)?;
                let delimiter = if lower.ends_with(".tsv") { '\t' } else { ',' };
                let (value, rows) = from_table(&table(&text, delimiter)?, filters, column, *of)?;
                (value, rows, 0, hex(text.as_bytes()))
            }
            Select::Json { pointer } if lower.ends_with(".json") => {
                let text = self.text(&file)?;
                let json: Value = serde_json::from_str(&text)
                    .map_err(|_| "The results file is not valid JSON.")?;
                let value = json
                    .pointer(pointer)
                    .and_then(Value::as_f64)
                    .ok_or("There is no number at that JSON pointer.")?;
                (value, 1, 0, hex(text.as_bytes()))
            }
            _ => return Err("The selection does not suit that kind of file.".into()),
        };
        let value = value * link.scale;
        if !value.is_finite() {
            return Err("The result is not a finite number.".into());
        }
        Ok(Reading {
            value,
            rows,
            missing,
            hash,
        })
    }

    /// The fingerprint of a link's figure file.
    fn image_hash(&self, image: Option<&str>) -> Option<String> {
        let image = image?;
        let extension = image.rsplit_once('.')?.1.to_ascii_lowercase();
        if !IMAGES.contains(&extension.as_str()) {
            return None;
        }
        let path = self.project.resolve(image).ok()?;
        let metadata = path.metadata().ok()?;
        (metadata.is_file() && metadata.len() <= MAX_IMAGE)
            .then(|| std::fs::read(path).ok())?
            .map(|bytes| hex(&bytes))
    }

    /// Whether the results changed since the link was made and its figure did not. Where there is
    /// no figure file to compare, a changed result counts.
    pub(crate) fn stale(&self, link: &ResultLink, reading: &Reading) -> bool {
        if link.figure.is_none() || reading.hash == link.source_hash {
            return false;
        }
        match (self.image_hash(link.image.as_deref()), &link.image_hash) {
            (Some(now), Some(saved)) => &now == saved,
            _ => true,
        }
    }
}

/// A results file of the project itself.
fn project_file(project: &Project, relative: &str) -> Option<PathBuf> {
    if !scope::results_name(relative) {
        return None;
    }
    let path = project.resolve(relative).ok()?;
    // Also where links lead.
    (scope::results_name(&project.relative(&path)) && path.is_file()).then_some(path)
}

/// What is selected, in words.
pub(crate) fn selection(select: &Select) -> String {
    match select {
        Select::Table {
            filters,
            column,
            statistic,
        } => {
            let filters: Vec<_> = filters.iter().map(|(c, v)| format!("{c} = {v}")).collect();
            let of = format!("{} of {column}", statistic.name());
            if filters.is_empty() {
                of
            } else {
                format!("{of} where {}", filters.join(" and "))
            }
        }
        Select::Json { pointer } => format!("JSON {pointer}"),
        Select::NetCdf {
            variable,
            ranges,
            statistic,
        } => {
            let ranges: Vec<_> = ranges
                .iter()
                .map(|(d, from, to)| format!("{d} {from}–{to}"))
                .collect();
            format!("{} of {variable} [{}]", statistic.name(), ranges.join(", "))
        }
    }
}

/// How the value was made, such as "mean of 12 rows × 100".
pub(crate) fn calculation(link: &ResultLink, reading: &Reading) -> String {
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut out = match &link.select {
        Select::Json { .. } => "JSON value".to_owned(),
        Select::Table { statistic, .. } => {
            format!("{} of {}", statistic.name(), count(reading.rows, "row"))
        }
        Select::NetCdf { statistic, .. } => {
            let name = if *statistic == Statistic::Mean {
                "unweighted mean"
            } else {
                statistic.name()
            };
            format!(
                "{name} of {}, {} missing",
                count(reading.rows, "value"),
                reading.missing
            )
        }
    };
    if link.scale != 1.0 {
        out.push_str(&format!(" × {}", link.scale));
    }
    out
}

/// A link as Claude is told about it: what it measures, and no value.
pub(crate) fn descriptor(link: &ResultLink, figure: Option<&str>) -> Value {
    let mut out = json!({
        "id": link.id,
        "name": link.name,
        "figure": figure,
        "units": link.units,
        "run": link.run,
    });
    let selected = match &link.select {
        Select::Table {
            filters,
            column,
            statistic,
        } => json!({ "column": column, "filters": filters, "statistic": statistic }),
        Select::Json { pointer } => json!({ "pointer": pointer, "statistic": "value" }),
        Select::NetCdf {
            variable,
            ranges,
            statistic,
        } => json!({ "variable": variable, "ranges": ranges, "statistic": statistic }),
    };
    if let (Some(out), Value::Object(selected)) = (out.as_object_mut(), selected) {
        out.extend(selected);
    }
    out
}

// ---------------------------------------------------------------------------
// Saved links
// ---------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    links: Vec<ResultLink>,
}

static WRITER: Mutex<()> = Mutex::new(());

pub(crate) fn load(history: &Path) -> Result<Vec<ResultLink>, String> {
    let failed = "The linked results could not be read.";
    match std::fs::read(history.join(LINKS_FILE)) {
        Ok(bytes) => serde_json::from_slice::<Saved>(&bytes)
            .map(|saved| saved.links)
            .map_err(|_| failed.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(failed.into()),
    }
}

/// Changes the saved links, one change at a time.
fn change<T>(
    history: &Path,
    change: impl FnOnce(&mut Vec<ResultLink>) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let mut links = load(history)?;
    let out = change(&mut links)?;
    let failed = "The linked results could not be saved.";
    let bytes = serde_json::to_vec_pretty(&Saved { links }).map_err(|_| failed)?;
    let temp = history.join(".results.tmp");
    std::fs::write(&temp, bytes).map_err(|_| failed)?;
    std::fs::rename(temp, history.join(LINKS_FILE)).map_err(|_| failed)?;
    Ok(out)
}

fn validate(link: &ResultLink) -> Result<(), String> {
    let long = |text: &str| text.chars().count() > MAX_TEXT;
    if link.name.trim().is_empty() {
        return Err("Name the link.".into());
    }
    if [&link.name, &link.units, &link.run, &link.path]
        .iter()
        .any(|t| long(t))
        || link.figure.as_deref().is_some_and(long)
    {
        return Err("A field is too long.".into());
    }
    if !link.scale.is_finite() || link.scale == 0.0 {
        return Err("The scale must be a number other than zero.".into());
    }
    Ok(())
}

/// Reads the value first, then saves the link with the fingerprints of what it read.
pub(crate) async fn save(sources: &Sources, mut link: ResultLink) -> Result<Reading, String> {
    validate(&link)?;
    let reading = sources.read(&link).await?;
    link.source_hash = reading.hash.clone();
    link.image_hash = sources.image_hash(link.image.as_deref());
    change(&sources.history, |links| {
        if let Some(found) = links.iter_mut().find(|l| l.id == link.id) {
            *found = link;
            return Ok(());
        }
        if links.len() >= MAX_LINKS {
            return Err("Remove a link first.".into());
        }
        let next = links
            .iter()
            .filter_map(|l| l.id.strip_prefix('r')?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        link.id = format!("r{}", next + 1);
        links.push(link);
        Ok(())
    })?;
    Ok(reading)
}

/// The author says the figure matches the results as they are now.
pub(crate) async fn figure_current(sources: &Sources, id: &str) -> Result<(), String> {
    let link = load(&sources.history)?
        .into_iter()
        .find(|l| l.id == id)
        .ok_or("That link is gone.")?;
    let reading = sources.read(&link).await?;
    let image = sources.image_hash(link.image.as_deref());
    change(&sources.history, |links| {
        if let Some(found) = links.iter_mut().find(|l| l.id == id) {
            found.source_hash = reading.hash;
            found.image_hash = image;
        }
        Ok(())
    })
}

/// A saved link with what it reads now.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    #[serde(flatten)]
    link: ResultLink,
    selection: String,
    value: Option<f64>,
    calculation: Option<String>,
    error: Option<String>,
    stale: bool,
}

pub(crate) async fn views(sources: &Sources) -> Result<Vec<View>, String> {
    let mut out = Vec::new();
    for link in load(&sources.history)? {
        let read = sources.read(&link).await;
        let stale = read.as_ref().is_ok_and(|r| sources.stale(&link, r));
        out.push(View {
            selection: selection(&link.select),
            value: read.as_ref().ok().map(|r| r.value),
            calculation: read.as_ref().ok().map(|r| calculation(&link, r)),
            error: read.err(),
            stale,
            link,
        });
    }
    Ok(out)
}

/// What the form can offer for a file.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Columns {
    Table { columns: Vec<String>, rows: usize },
    Json,
    NetCdf { variables: Vec<Described> },
}

pub(crate) async fn columns(
    sources: &Sources,
    folder: Option<&str>,
    path: &str,
) -> Result<Columns, String> {
    let file = sources.file(folder, path)?;
    let lower = path.to_ascii_lowercase();
    if netcdf_name(&lower) {
        let (header, _) = sources.ncks.header(&file).await?;
        return Ok(Columns::NetCdf {
            variables: header.describe(),
        });
    }
    if lower.ends_with(".json") {
        return Ok(Columns::Json);
    }
    let delimiter = if lower.ends_with(".tsv") { '\t' } else { ',' };
    let table = table(&sources.text(&file)?, delimiter)?;
    Ok(Columns::Table {
        rows: table.rows.len(),
        columns: table.header,
    })
}

/// The value the form would save, and for NetCDF what each range covers.
#[derive(Debug, Serialize)]
pub(crate) struct Trial {
    #[serde(flatten)]
    reading: Reading,
    calculation: String,
    coordinates: Vec<Ends>,
}

pub(crate) async fn trial(sources: &Sources, link: &ResultLink) -> Result<Trial, String> {
    validate(link)?;
    let reading = sources.read(link).await?;
    let coordinates = match &link.select {
        Select::NetCdf { ranges, .. } => {
            let file = sources.file(link.folder.as_deref(), &link.path)?;
            let (header, _) = sources.ncks.header(&file).await?;
            sources.ncks.ends(&file, &header, ranges).await?
        }
        _ => Vec::new(),
    };
    Ok(Trial {
        calculation: calculation(link, &reading),
        coordinates,
        reading,
    })
}

/// The results files of the project or an approved folder.
fn files(sources: &Sources, folder: Option<&str>) -> Result<Vec<String>, String> {
    fn visit(nodes: &[FileNode], project: &Project, out: &mut Vec<String>) {
        for node in nodes {
            match &node.children {
                Some(children) => visit(children, project, out),
                None if project_file(project, &node.path).is_some() => out.push(node.path.clone()),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    match folder {
        None => visit(
            &sources.project.tree(&[]).map_err(err)?,
            &sources.project,
            &mut out,
        ),
        Some(folder) => {
            let approved = scope::approved(&sources.history)
                .into_iter()
                .find(|f| f.path.to_str() == Some(folder))
                .ok_or(NOT_AVAILABLE)?;
            out = scope::list_results(&sources.guard, &approved.path, limit)
                .into_iter()
                .map(|e| e.path)
                .collect();
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// What the open project's results are read with.
pub(crate) fn sources(app: &AppHandle, state: &AppState) -> CmdResult<Sources> {
    let project = state.project()?;
    let history = History::open(app, project.root()).map_err(err)?.dir;
    let data = app.path().app_local_data_dir().map_err(err)?;
    Ok(Sources {
        guard: Guard::new(project.root(), &data),
        project,
        history,
        ncks: Ncks::from_env(),
    })
}

#[tauri::command]
pub(crate) async fn result_links(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Vec<View>> {
    views(&sources(&app, &state)?).await
}

#[tauri::command]
pub(crate) async fn result_files(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Option<String>,
) -> CmdResult<Vec<String>> {
    files(&sources(&app, &state)?, folder.as_deref())
}

#[tauri::command]
pub(crate) async fn result_columns(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Option<String>,
    path: String,
) -> CmdResult<Columns> {
    columns(&sources(&app, &state)?, folder.as_deref(), &path).await
}

#[tauri::command]
pub(crate) async fn read_result_link(
    app: AppHandle,
    state: State<'_, AppState>,
    link: ResultLink,
) -> CmdResult<Trial> {
    trial(&sources(&app, &state)?, &link).await
}

#[tauri::command]
pub(crate) async fn save_result_link(
    app: AppHandle,
    state: State<'_, AppState>,
    link: ResultLink,
) -> CmdResult<Reading> {
    save(&sources(&app, &state)?, link).await
}

#[tauri::command]
pub(crate) async fn remove_result_link(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<()> {
    change(&sources(&app, &state)?.history, |links| {
        links.retain(|l| l.id != id);
        Ok(())
    })
}

#[tauri::command]
pub(crate) async fn result_figure_current(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<()> {
    figure_current(&sources(&app, &state)?, &id).await
}

#[cfg(all(test, unix))]
pub(super) mod tests;
