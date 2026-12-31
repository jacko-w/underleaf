//! The only way AI code reads files that are not part of the manuscript: from a few folders the
//! author approved, under fixed rules. Every check is made again when a file is opened, and
//! anything unclear is refused.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use walkdir::WalkDir;

use crate::backups::private_name;

pub(crate) const MAX_FOLDERS: usize = 3;
/// The most lines in one excerpt.
pub(crate) const MAX_LINES: usize = 400;
const MAX_FILE: u64 = 1024 * 1024;
const MAX_LISTED: usize = 2_000;
/// Bounds the walk of a folder full of files that cannot be read anyway.
const MAX_VISITED: usize = 20_000;
const MAX_DEPTH: usize = 16;
const FOLDERS_FILE: &str = "ai-folders.json";
/// Code, data and notes. Not `tex`, `bib`, `pdf` or `docx`: a copy of the manuscript could show
/// hidden text.
const EXTENSIONS: [&str; 23] = [
    "py", "r", "jl", "m", "ipynb", "c", "cc", "cpp", "h", "hpp", "f", "f90", "rs", "sh", "sql",
    "yaml", "yml", "toml", "json", "csv", "tsv", "txt", "md",
];
/// Results files, which Underleaf reads itself for linked numbers and never shows to a model.
/// NetCDF is deliberately not among `EXTENSIONS`.
const RESULTS: [&str; 6] = ["csv", "tsv", "json", "nc", "nc4", "cdf"];
/// What Underleaf's own export of the manuscript is called.
const EXPORTED: &str = "manuscript.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Missing, outside the rules or unreadable: all the same words, so nothing is revealed.
    Unavailable,
    Secret,
}

impl Refused {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Not available.",
            Self::Secret => "Not available: it may contain a secret.",
        }
    }
}

/// Names that may hold keys or passwords, on top of those backups leave out.
fn secret_name(name: &str) -> bool {
    let name = name.to_lowercase();
    private_name(&name)
        || name.starts_with(".env")
        || ["secret", "credential", "token"]
            .iter()
            .any(|word| name.contains(word))
        || name == ".netrc"
        || name.ends_with(".p12")
}

/// One name on the way to a file.
fn allowed_part(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && !secret_name(name)
}

fn allowed_as(name: &str, extensions: &[&str]) -> bool {
    allowed_part(name)
        && name.to_lowercase() != EXPORTED
        && name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty() && extensions.contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn allowed_file(name: &str) -> bool {
    allowed_as(name, &EXTENSIONS)
}

/// The names of a relative path that is allowed by its spelling alone.
fn parts<'a>(relative: &'a str, extensions: &[&str]) -> Option<Vec<&'a str>> {
    if relative.len() > 1024 {
        return None;
    }
    let parts: Vec<&str> = relative.split('/').collect();
    let (file, folders) = parts.split_last()?;
    (parts.len() <= MAX_DEPTH
        && folders.iter().all(|p| allowed_part(p))
        && allowed_as(file, extensions))
    .then_some(parts)
}

/// Whether a relative path may name a results file.
pub(crate) fn results_name(relative: &str) -> bool {
    parts(relative, &RESULTS).is_some()
}

/// Which file or folder this is, however its path is spelt.
#[cfg(unix)]
fn identity(metadata: &std::fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino())
}

#[cfg(not(unix))]
fn identity(_: &std::fs::Metadata) -> (u64, u64) {
    (0, 0)
}

/// Whether `inner` is `outer` or is inside it. Compares the folders themselves, so another
/// spelling of a path (letter case, links) makes no difference.
fn within(inner: &Path, outer: &Path) -> bool {
    let Ok(outer_id) = std::fs::metadata(outer).map(|m| identity(&m)) else {
        return inner.starts_with(outer);
    };
    inner.starts_with(outer)
        || inner
            .ancestors()
            .any(|a| std::fs::metadata(a).is_ok_and(|m| identity(&m) == outer_id))
}

/// What an approved folder must stay clear of.
#[derive(Debug, Clone)]
pub(crate) struct Guard {
    project: PathBuf,
    data: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Guard {
    /// `data` is where the app keeps its own files, including older copies of the manuscript.
    pub(crate) fn new(project: &Path, data: &Path) -> Self {
        let older = data.with_file_name("me.aliperti.texcraft");
        let canonical = |p: PathBuf| p.canonicalize().unwrap_or(p);
        Self {
            project: project.to_path_buf(),
            data: vec![canonical(data.to_path_buf()), canonical(older)],
            home: std::env::var_os("HOME").map(|h| canonical(h.into())),
        }
    }

    /// The canonical form of a folder that may be read.
    pub(crate) fn check(&self, folder: &Path) -> Result<PathBuf, &'static str> {
        let folder = folder
            .canonicalize()
            .map_err(|_| "That folder cannot be opened.")?;
        if !cfg!(unix) || !folder.is_dir() || folder.to_str().is_none() {
            return Err("That folder cannot be opened.");
        }
        if folder.parent().is_none()
            || folder.components().count() < 3
            || self
                .home
                .as_deref()
                .is_some_and(|home| within(home, &folder))
        {
            return Err("Choose a folder further down than your home folder.");
        }
        if folder
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            return Err("Hidden folders cannot be read.");
        }
        if within(&folder, &self.project) || within(&self.project, &folder) {
            return Err("Choose a folder that does not overlap the manuscript project.");
        }
        if self
            .data
            .iter()
            .any(|data| within(&folder, data) || within(data, &folder))
        {
            return Err("Underleaf's own data cannot be read.");
        }
        Ok(folder)
    }

    /// Whether a stored folder is still what was approved.
    pub(crate) fn usable(&self, folder: &Path) -> bool {
        self.check(folder).is_ok_and(|found| found == folder)
    }
}

// ---------------------------------------------------------------------------
// The approved folders
// ---------------------------------------------------------------------------

/// One approved folder. Its id stays the same while it is approved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub(crate) id: String,
    pub(crate) path: PathBuf,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    folders: Vec<Stored>,
}

const IDS: [&str; MAX_FOLDERS] = ["f1", "f2", "f3"];

static WRITER: Mutex<()> = Mutex::new(());

/// The stored list, kept in the project's history folder. A damaged file approves nothing.
pub(crate) fn approved(history: &Path) -> Vec<Stored> {
    let saved: Saved = std::fs::read(history.join(FOLDERS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut used = Vec::new();
    saved
        .folders
        .into_iter()
        .filter(|f| {
            let new = IDS.contains(&f.id.as_str()) && !used.contains(&f.id);
            used.push(f.id.clone());
            new
        })
        .collect()
}

fn store(history: &Path, folders: Vec<Stored>) -> Result<(), &'static str> {
    let failed = "The folder list could not be saved.";
    let bytes = serde_json::to_vec_pretty(&Saved { folders }).map_err(|_| failed)?;
    let temp = history.join(".ai-folders.tmp");
    std::fs::write(&temp, bytes).map_err(|_| failed)?;
    std::fs::rename(temp, history.join(FOLDERS_FILE)).map_err(|_| failed)
}

/// Adds a folder the author chose in the system's dialog.
pub(crate) fn approve(history: &Path, guard: &Guard, chosen: &Path) -> Result<(), &'static str> {
    let path = guard.check(chosen)?;
    let _lock = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let mut folders = approved(history);
    if folders.iter().any(|f| f.path == path) {
        return Ok(());
    }
    let id = IDS
        .iter()
        .find(|id| !folders.iter().any(|f| f.id == **id))
        .ok_or("Three folders are approved already. Remove one first.")?;
    folders.push(Stored {
        id: (*id).to_owned(),
        path,
    });
    store(history, folders)
}

pub(crate) fn remove(history: &Path, id: &str) -> Result<(), &'static str> {
    let _lock = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let mut folders = approved(history);
    folders.retain(|f| f.id != id);
    store(history, folders)
}

// ---------------------------------------------------------------------------
// Listing and reading
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Entry {
    pub(crate) path: String,
    pub(crate) size: u64,
}

/// A file with more than one name may be a second name of a hidden manuscript file.
#[cfg(unix)]
fn single(metadata: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(metadata) == 1
}

#[cfg(not(unix))]
fn single(_: &std::fs::Metadata) -> bool {
    false
}

/// The files of a folder that may be read. Links are neither listed nor followed.
pub(crate) fn list(guard: &Guard, folder: &Path) -> Vec<Entry> {
    listing(guard, folder, allowed_file, |_| MAX_FILE)
}

/// The results files of a folder. `limit` is the largest size for a name.
pub(crate) fn list_results(guard: &Guard, folder: &Path, limit: fn(&str) -> u64) -> Vec<Entry> {
    listing(guard, folder, |name| allowed_as(name, &RESULTS), limit)
}

fn listing(
    guard: &Guard,
    folder: &Path,
    allowed: fn(&str) -> bool,
    limit: fn(&str) -> u64,
) -> Vec<Entry> {
    if !guard.usable(folder) {
        return Vec::new();
    }
    WalkDir::new(folder)
        .follow_links(false)
        .max_depth(MAX_DEPTH)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || e.file_name().to_str().is_some_and(allowed_part))
        .take(MAX_VISITED)
        .flatten()
        .filter(|e| e.file_type().is_file() && e.file_name().to_str().is_some_and(allowed))
        .filter_map(|e| {
            let metadata = e.metadata().ok()?;
            let path = e.path().strip_prefix(folder).ok()?.to_str()?.to_owned();
            (metadata.len() <= limit(&path) && single(&metadata)).then_some(Entry {
                path,
                size: metadata.len(),
            })
        })
        .take(MAX_LISTED)
        .collect()
}

/// Whether the folder holds exactly this name. A file system that ignores letter case would
/// otherwise open a file under a spelling that passes the name rules.
fn listed(folder: &Path, name: &str) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| entries.flatten().any(|e| e.file_name() == name))
}

/// Opens one name inside an open folder, never following a link.
#[cfg(unix)]
fn open_at(folder: &File, name: &str, directory: bool) -> Option<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let name = std::ffi::CString::new(name).ok()?;
    let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    if directory {
        flags |= libc::O_DIRECTORY;
    }
    // SAFETY: the folder is open and the name is a NUL terminated string.
    let found = unsafe { libc::openat(folder.as_raw_fd(), name.as_ptr(), flags) };
    // SAFETY: a new descriptor that nothing else owns.
    (found >= 0).then(|| unsafe { File::from_raw_fd(found) })
}

#[cfg(not(unix))]
fn open_at(_: &File, _: &str, _: bool) -> Option<File> {
    None
}

#[cfg(unix)]
fn open_folder(path: &Path) -> Option<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
        .ok()
}

#[cfg(not(unix))]
fn open_folder(_: &Path) -> Option<File> {
    None
}

/// Opens a file below an approved folder, one name at a time, then checks that what was opened
/// is still inside it. `relative` has passed `parts`.
fn open(guard: &Guard, folder: &Path, parts: &[&str], limit: u64) -> Option<File> {
    if !guard.usable(folder) {
        return None;
    }
    let project = identity(&std::fs::metadata(&guard.project).ok()?);
    let mut at = folder.to_path_buf();
    let mut opened = open_folder(folder)?;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if !listed(&at, part) {
            return None;
        }
        opened = open_at(&opened, part, !last)?;
        at.push(part);
        if identity(&opened.metadata().ok()?) == project {
            return None;
        }
    }
    let metadata = opened.metadata().ok()?;
    let now = at.canonicalize().ok()?;
    let found = std::fs::symlink_metadata(&now).ok()?;
    (now == at
        && identity(&found) == identity(&metadata)
        && guard.usable(folder)
        && metadata.is_file()
        && single(&metadata)
        && metadata.len() <= limit)
        .then_some(opened)
}

/// Where a results file of an approved folder is, after the checks every read gets.
pub(crate) fn results_file(
    guard: &Guard,
    folder: &Path,
    relative: &str,
    limit: u64,
) -> Option<PathBuf> {
    let parts = parts(relative, &RESULTS)?;
    open(guard, folder, &parts, limit)?;
    Some(folder.join(relative))
}

/// The cells of a notebook without their outputs, which can hold anything.
fn cells(notebook: &str) -> Option<String> {
    let notebook: Value = serde_json::from_str(notebook).ok()?;
    let mut out = String::new();
    for (i, cell) in notebook["cells"].as_array()?.iter().enumerate() {
        let kind = match cell["cell_type"].as_str()? {
            "code" => "code",
            "markdown" => "markdown",
            _ => "raw",
        };
        let source = match &cell["source"] {
            Value::String(text) => text.clone(),
            Value::Array(lines) => lines
                .iter()
                .map(Value::as_str)
                .collect::<Option<String>>()?,
            _ => return None,
        };
        out.push_str(&format!("# In cell {} ({kind})\n{source}\n", i + 1));
    }
    Some(out)
}

/// Whether `text` holds `prefix` and then at least `length` characters of a key.
fn key(text: &str, prefix: &str, length: usize, part: fn(u8) -> bool) -> bool {
    text.match_indices(prefix).any(|(at, _)| {
        let before = at.checked_sub(1).map(|i| text.as_bytes()[i]);
        !before.is_some_and(|b| b.is_ascii_alphanumeric())
            && text.as_bytes()[at + prefix.len()..]
                .iter()
                .take_while(|&&b| part(b))
                .count()
                >= length
    })
}

pub(crate) fn holds_secret(text: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (text.contains("-----BEGIN") && text.contains("PRIVATE KEY"))
        || key(text, "sk-", 16, |b| {
            b.is_ascii_alphanumeric() || b"-_".contains(&b)
        })
        || key(text, "AKIA", 16, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit()
        })
        || key(text, "ghp_", 16, word)
        || key(text, "github_pat_", 16, word)
}

/// The whole of an allowed file. The whole is searched for keys, so an excerpt cannot start
/// below the line that gives one away.
pub(crate) fn text(guard: &Guard, folder: &Path, relative: &str) -> Result<String, Refused> {
    let file = parts(relative, &EXTENSIONS)
        .and_then(|parts| open(guard, folder, &parts, MAX_FILE))
        .ok_or(Refused::Unavailable)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Refused::Unavailable)?;
    if bytes.len() as u64 > MAX_FILE || bytes.contains(&0) {
        return Err(Refused::Unavailable);
    }
    let mut text = String::from_utf8(bytes).map_err(|_| Refused::Unavailable)?;
    if relative.to_ascii_lowercase().ends_with(".ipynb") {
        text = cells(&text).ok_or(Refused::Unavailable)?;
    }
    if holds_secret(&text) {
        return Err(Refused::Secret);
    }
    Ok(text)
}

/// Lines `from` to `to` of a file, counted from one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Excerpt {
    pub(crate) path: String,
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) total: usize,
    pub(crate) lines: Vec<String>,
}

pub(crate) fn read(
    guard: &Guard,
    folder: &Path,
    relative: &str,
    from: usize,
    to: usize,
) -> Result<Excerpt, Refused> {
    let text = text(guard, folder, relative)?;
    let total = text.lines().count();
    if from == 0 || to < from || from > total {
        return Err(Refused::Unavailable);
    }
    let to = to.min(total).min(from.saturating_add(MAX_LINES - 1));
    Ok(Excerpt {
        path: relative.to_owned(),
        from,
        to,
        total,
        lines: text
            .lines()
            .skip(from - 1)
            .take(to - from + 1)
            .map(str::to_owned)
            .collect(),
    })
}

// ---------------------------------------------------------------------------
// The revision of a folder that is a Git checkout
// ---------------------------------------------------------------------------

/// A small file of Git's own, not reached through a link.
fn git_file(git: &Path, name: &str) -> Option<String> {
    let path = git.join(name);
    if path.canonicalize().ok()? != path || !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(MAX_FILE)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

fn commit(folder: &Path) -> Option<String> {
    let git = folder.join(".git");
    let head = git_file(&git, "HEAD")?;
    let head = head.trim();
    let found = match head.strip_prefix("ref: ") {
        None => head.to_owned(),
        Some(name) => {
            if !name.starts_with("refs/")
                || name.split('/').any(|p| p.is_empty() || p.starts_with('.'))
            {
                return None;
            }
            match git_file(&git, name) {
                Some(commit) => commit.trim().to_owned(),
                None => git_file(&git, "packed-refs")?
                    .lines()
                    .filter_map(|line| line.split_once(' '))
                    .find(|(_, packed)| *packed == name)?
                    .0
                    .to_owned(),
            }
        }
    };
    (matches!(found.len(), 40 | 64) && found.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| found[..12].to_owned())
}

/// Which commit the folder is on, read without running Git.
pub(crate) fn revision(folder: &Path) -> String {
    format!(
        "commit {}, uncommitted changes not checked",
        commit(folder).as_deref().unwrap_or("unavailable")
    )
}

#[cfg(all(test, unix))]
mod tests;
