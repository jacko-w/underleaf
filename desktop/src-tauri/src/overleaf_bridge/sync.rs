//! Explicit, version-checked text sync. Bulk olcli sync may replace a document
//! with an upload, and even its dry run can write to the working directory.
use super::{checkout::linked_id, pause, read_json, run, AppState, BridgeError, Exchange, Result};
use crate::backups::History;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State};
use texcraft_core::project::{Project, MAX_TEXT_FILE_BYTES};
use tokio::sync::Mutex;

static SYNC: Mutex<()> = Mutex::const_new(());
static LAST_COMPARISON: Mutex<Option<(PathBuf, Comparison)>> = Mutex::const_new(None);
const CHANGED: BridgeError = BridgeError::Folder {
    message: "The project changed. Compare again before syncing.",
};
const IO: BridgeError = BridgeError::Folder {
    message: "Could not safely read or save the project. Check file access and free space.",
};
const REVIEW_NEEDED: &str = "A new file, figure or conflict needs your review.";
const UNVERIFIED: &str = "The sync could not be verified. Compare before retrying.";
const FORMAT: BridgeError = BridgeError::Folder {
    message: "Unexpected olcli diff output. Check the installed olcli version.",
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    last_pull: Option<String>,
    remote_manifest: Option<Vec<String>>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    path: String,
    local: Option<String>,
    remote: Option<String>,
    base: Option<String>,
    version: Option<u64>,
    blocked: Option<String>,
    has_remote: bool,
}

#[derive(Clone, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comparison {
    project_id: String,
    files: Vec<File>,
}

#[derive(Deserialize)]
pub(crate) struct Resolution {
    file: File,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    project_id: String,
    path: String,
    version: Option<u64>,
    changed: bool,
    will_create: bool,
}

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !matches!(
                    part.to_ascii_lowercase().as_str(),
                    "build" | "node_modules" | "target"
                )
        })
}

fn differences(output: &str) -> Result<Vec<(char, String)>> {
    let mut lines = output.lines();
    if output.starts_with("No differences — local files match \"") {
        if lines.count() == 2 && output.contains("\n  remote fetched ") {
            return Ok(Vec::new());
        }
        return Err(FORMAT);
    }
    let mut files = Vec::new();
    for line in lines.by_ref() {
        if line.is_empty() {
            break;
        }
        let (kind, path) = line.split_once("  ").ok_or(FORMAT)?;
        if !matches!(kind, "A" | "D" | "M") || !safe_path(path) {
            return Err(FORMAT);
        }
        files.push((kind.chars().next().unwrap(), path.to_owned()));
    }
    let summary = lines.next().ok_or(FORMAT)?;
    if files.is_empty() || !summary.starts_with(&format!("{} file(s) differ from ", files.len())) {
        return Err(FORMAT);
    }
    Ok(files)
}

pub(super) async fn forget_comparison() {
    *LAST_COMPARISON.lock().await = None;
}

async fn diff(root: &Path, id: &str, exchange: &Exchange) -> Result<Vec<(char, String)>> {
    if linked_id(root)? != id {
        return Err(CHANGED);
    }
    let args = ["diff", "--name-only", "--", id, "."];
    let bytes = run(&args, Some(root), exchange).await?;
    differences(std::str::from_utf8(&bytes).map_err(|_| FORMAT)?)
}

fn source(path: &str) -> bool {
    matches!(
        path.rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "tex" | "ltx" | "bib" | "sty" | "cls" | "bst" | "tikz" | "md" | "txt" | "csv"
    )
}

fn local_bytes(root: &Path, path: &str) -> Result<Option<Vec<u8>>> {
    let mut file = root.to_owned();
    for part in path.split('/') {
        file.push(part);
        match file.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => return Err(IO),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(IO),
        }
    }
    if !file.is_file() || file.metadata().map_err(|_| IO)?.len() > MAX_TEXT_FILE_BYTES {
        return Err(IO);
    }
    Ok(Some(fs::read(file).map_err(|_| IO)?))
}

fn text(bytes: Vec<u8>) -> Result<String> {
    if bytes.len() as u64 > MAX_TEXT_FILE_BYTES || bytes.contains(&0) {
        return Err(IO);
    }
    String::from_utf8(bytes)
        .map(|s| s.replace("\r\n", "\n"))
        .map_err(|_| IO)
}

fn local(root: &Path, path: &str) -> Result<Option<String>> {
    local_bytes(root, path)?.map(text).transpose()
}

async fn download(root: &Path, id: &str, path: &str, exchange: &Exchange) -> Result<Vec<u8>> {
    let args = ["download", "--output", "-", "--", path, id];
    run(&args, Some(root), exchange).await
}

fn scratch(dir: &Path, name: &str, value: &str) -> Result<String> {
    let file = dir.join(name);
    fs::write(&file, value).map_err(|_| IO)?;
    file.into_os_string().into_string().map_err(|_| IO)
}

async fn inspect(
    root: &Path,
    dir: &Path,
    id: &str,
    meta: &Metadata,
    kind: char,
    path: String,
    exchange: &Exchange,
) -> Result<File> {
    let mut file = File {
        path,
        local: None,
        remote: None,
        base: None,
        version: None,
        blocked: None,
        has_remote: kind != 'A',
    };
    let path = &file.path;
    if !source(path) || path.to_ascii_lowercase().ends_with("cookies.txt") {
        file.blocked =
            Some("Compare separate copies of this file. Automatic replacement is disabled.".into());
        return Ok(file);
    }
    let Some(manifest) = meta
        .remote_manifest
        .as_ref()
        .filter(|_| meta.last_pull.is_some())
    else {
        file.blocked = Some("No shared baseline. Download the Overleaf project into an empty folder and bring your edits across.".into());
        return Ok(file);
    };
    file.local = local(root, path)?;
    if (kind == 'D') != file.local.is_none() {
        return Err(CHANGED);
    }
    file.base = local(root, &format!(".olcli-base/{path}"))?;
    if kind == 'A' && (file.base.is_some() || manifest.contains(path)) {
        file.blocked = Some("Missing on Overleaf. The local copy will be kept.".into());
        return Ok(file);
    }
    if kind == 'M' && file.base.is_none() {
        file.blocked = Some("No common version for this file. Compare a fresh download before replacing either copy.".into());
        return Ok(file);
    }
    if kind != 'A' {
        file.remote = Some(text(download(root, id, path, exchange).await?)?);
    }
    // A no-op edit preview confirms the downloaded text matches the live OT version.
    let from = scratch(dir, "remote.txt", file.remote.as_deref().unwrap_or(""))?;
    let response = read_json(
        &[
            "edit",
            "--dry-run",
            "--json",
            "--create",
            "--from",
            &from,
            "--",
            path,
            id,
        ],
        Some(root),
        exchange,
    )
    .await;
    let _ = fs::remove_file(from);
    let plan: Probe = match response {
        Err(BridgeError::Failed { code: Some(1), .. }) => {
            file.blocked = Some(
                "Couldn’t verify an editable Overleaf document. No upload will be attempted."
                    .into(),
            );
            return Ok(file);
        }
        other => other?,
    };
    if plan.project_id != id
        || plan.path != *path
        || plan.will_create != (kind == 'A')
        || plan.version.is_none() != plan.will_create
        || (!plan.will_create && plan.changed)
    {
        return Err(CHANGED);
    }
    file.version = plan.version;
    Ok(file)
}

async fn compare(root: &Path, dir: &Path, id: &str, exchange: &Exchange) -> Result<Comparison> {
    let differences = diff(root, id, exchange).await?;
    // A timed-out edit may already have landed. Only advance its base if
    // a fresh read confirms equality. Never replay a write during comparison.
    let pending = dir.join("unconfirmed");
    if let Ok(path) = fs::read_to_string(&pending) {
        if safe_path(&path) && source(&path) && !differences.iter().any(|(_, p)| p == &path) {
            if let Some(value) = local(root, &path)? {
                let remote = text(download(root, id, &path, exchange).await?)?;
                if remote == value && linked_id(root)? == id {
                    save_base(&Project::open(root).map_err(|_| IO)?, &path, &value).await?;
                    fs::remove_file(pending).map_err(|_| IO)?;
                }
            }
        }
    }
    let meta: Metadata =
        serde_json::from_slice(&fs::read(root.join(".olcli.json")).map_err(|_| IO)?)
            .map_err(|_| IO)?;
    let mut files = Vec::new();
    for (kind, path) in differences {
        files.push(inspect(root, dir, id, &meta, kind, path, exchange).await?);
    }
    Ok(Comparison {
        project_id: id.into(),
        files,
    })
}

fn unchanged(root: &Path, id: &str, file: &File) -> Result<()> {
    if linked_id(root)? != id || local(root, &file.path)? != file.local {
        return Err(CHANGED);
    }
    Ok(())
}

async fn apply(
    project: &Project,
    dir: &Path,
    id: &str,
    resolution: &Resolution,
    exchange: &Exchange,
) -> Result<()> {
    let root = project.root();
    let Resolution { file, text: result } = resolution;
    let path = file.path.as_str();
    unchanged(root, id, file)?;
    if file.remote.as_ref() != Some(result) {
        let from = scratch(dir, "result.txt", result)?;
        let base = scratch(dir, "remote.txt", file.remote.as_deref().unwrap_or(""))?;
        let mut args = vec!["edit", "--json", "--from", &from, "--base", &base];
        let version;
        if let Some(number) = file.version {
            version = number.to_string();
            args.extend(["--expected-version", &version]);
        } else {
            args.push("--create");
        }
        args.extend(["--", path, id]);
        let sent = run(&args, Some(root), exchange).await;
        let _ = fs::remove_file(from);
        let _ = fs::remove_file(base);
        sent?;
        // Confirm the pushed text landed intact on Overleaf (skip for pull-only files).
        if text(download(root, id, path, exchange).await?)? != *result {
            return Err(CHANGED);
        }
    }
    unchanged(root, id, file)?;
    if local_bytes(root, path)?.as_deref() != Some(result.as_bytes()) {
        project
            .write(path, result.as_bytes())
            .await
            .map_err(|_| IO)?;
    }
    if local(root, path)?.as_ref() != Some(result) {
        return Err(CHANGED);
    }
    save_base(project, path, result).await
}

async fn save_base(project: &Project, path: &str, result: &str) -> Result<()> {
    let root = project.root();
    let base = format!(".olcli-base/{path}");
    local_bytes(root, &base)?;
    project
        .write(&base, result.as_bytes())
        .await
        .map_err(|_| IO)
}

fn history(app: &AppHandle, root: &Path) -> Result<History> {
    History::open(app, root).map_err(|_| IO)
}

/// Reads both copies. While paused this is only allowed to prepare a release that is due.
async fn compare_project(records: &Path, dir: &Path, root: &Path, now: u64) -> Result<Comparison> {
    let exchange = match Exchange::project(records, root).await {
        Err(BridgeError::Incognito) => Exchange::due(records, root, now).await?,
        other => other?,
    };
    let _guard = SYNC.lock().await;
    let id = linked_id(root)?;
    let comparison = compare(root, dir, &id, &exchange).await?;
    *LAST_COMPARISON.lock().await = Some((root.to_owned(), comparison.clone()));
    Ok(comparison)
}

#[tauri::command]
pub(crate) async fn compare_overleaf(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Comparison> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    let records = pause::records_dir(&app)?;
    let storage = history(&app, &root)?;
    compare_project(&records, &storage.dir, &root, crate::backups::now()).await
}

fn unfinished(text: &str) -> bool {
    text.contains('\0')
        || text.len() as u64 > MAX_TEXT_FILE_BYTES
        || text
            .lines()
            .any(|s| s.starts_with("<<<<<<<") || s.starts_with(">>>>>>>") || s == "=======")
}

fn validate(current: &Comparison, resolutions: &[Resolution]) -> Result<()> {
    if resolutions.iter().any(|r| {
        r.file.blocked.is_some() || !current.files.contains(&r.file) || unfinished(&r.text)
    }) {
        return Err(CHANGED);
    }
    Ok(())
}

/// An unattended release sends every pending edit or nothing. Files that only exist on
/// Overleaf aren't pending edits.
fn needs_review(root: &Path, current: &Comparison, resolutions: &[Resolution]) -> bool {
    current.files.iter().any(|file| {
        // Blocked files are reported without their contents, so ask the disk.
        let pending = file.local.is_some()
            || (file.blocked.is_some() && root.join(&file.path).symlink_metadata().is_ok());
        pending
            && (file.blocked.is_some()
                || file.remote.is_none()
                || !resolutions
                    .iter()
                    .any(|r| r.file.path == file.path && !unfinished(&r.text)))
    })
}

/// The whole of a sync. `release` is set only for the scheduled release of a paused
/// project, which must still be authorised when it gets here.
async fn sync_project(
    state: &AppState,
    (project, storage): (Project, History),
    records: &Path,
    now: u64,
    project_id: &str,
    resolutions: Vec<Resolution>,
    release: bool,
) -> Result<()> {
    let root = project.root();
    // The gate always comes before the sync mutex.
    let exchange = if release {
        Exchange::release(records, root, now).await?
    } else {
        Exchange::project(records, root).await?
    };
    let _guard = SYNC.lock().await;
    let _compile = state.compile_lock.lock().await;
    // Reuse the just-completed comparison instead of re-downloading and re-probing every file;
    // local files are verified against disk below and Overleaf enforces `--expected-version`.
    let cached = LAST_COMPARISON
        .lock()
        .await
        .take()
        .filter(|(cached_root, c)| cached_root == root && c.project_id == project_id)
        .map(|(_, c)| c);
    let current = match cached {
        Some(c) if !release => c,
        seen => {
            let fresh = compare(root, &storage.dir, project_id, &exchange).await?;
            // Nobody is watching a release: it must act on exactly what was just resolved.
            if release && seen.is_some_and(|seen| seen != fresh) {
                return Err(CHANGED);
            }
            fresh
        }
    };
    if release && needs_review(root, &current, &resolutions) {
        exchange.block(REVIEW_NEEDED)?;
        return Err(BridgeError::Folder {
            message: REVIEW_NEEDED,
        });
    }
    // A release may have nothing to send; a manual sync always selects something.
    if !release && resolutions.is_empty() {
        return Err(CHANGED);
    }
    validate(&current, &resolutions)?;
    for (index, resolution) in resolutions.iter().enumerate() {
        let path = &resolution.file.path;
        if release && resolutions[..index].iter().any(|r| &r.file.path == path) {
            return Err(CHANGED);
        }
        if release && resolution.file.local.is_none() {
            return Err(CHANGED);
        }
        unchanged(root, project_id, &resolution.file)?;
    }
    storage.clone().sync_snapshot(false).await.map_err(|_| IO)?;
    if release {
        if state.open_root().as_deref() != Some(root) {
            return Err(CHANGED);
        }
        exchange.spend()?;
    }
    let sent = send(state, &project, storage, &current, &resolutions, &exchange).await;
    if release {
        match &sent {
            Ok(()) => exchange.complete()?,
            // If this can't be saved either, the record stays `Running` and blocks later.
            Err(_) => {
                let _ = exchange.block(UNVERIFIED);
            }
        }
    }
    sent
}

async fn send(
    state: &AppState,
    project: &Project,
    storage: History,
    current: &Comparison,
    resolutions: &[Resolution],
    exchange: &Exchange,
) -> Result<()> {
    let root = project.root();
    let project_id = &current.project_id;
    let pending = storage.dir.join("unconfirmed");
    for (completed, resolution) in resolutions.iter().enumerate() {
        if state.open_root().as_deref() != Some(root) {
            return Err(CHANGED);
        }
        fs::write(&pending, &resolution.file.path).map_err(|_| IO)?;
        if let Err(reason) = apply(project, &storage.dir, project_id, resolution, exchange).await {
            return Err(BridgeError::SyncInterrupted {
                completed,
                reason: Box::new(reason),
            });
        }
        fs::remove_file(&pending).map_err(|_| IO)?;
    }
    // Only fetch a full trailing project diff when every differing file was synced, so a
    // partial sync doesn't download the entire remote zip just to learn diffs remain.
    let verified_all = if resolutions.len() == current.files.len() {
        let remaining = diff(root, project_id, exchange).await?;
        if remaining
            .iter()
            .any(|(_, path)| resolutions.iter().any(|r| &r.file.path == path))
        {
            return Err(CHANGED);
        }
        remaining.is_empty()
    } else {
        false
    };
    storage.sync_snapshot(verified_all).await.map_err(|_| IO)
}

#[tauri::command]
pub(crate) async fn sync_overleaf(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    resolutions: Vec<Resolution>,
    release: Option<bool>,
) -> Result<()> {
    let project = state.project().map_err(|_| BridgeError::NoProject)?;
    let storage = history(&app, project.root())?;
    let release = release.unwrap_or(false);
    let result = sync_project(
        &state,
        (project, storage),
        &pause::records_dir(&app)?,
        crate::backups::now(),
        &project_id,
        resolutions,
        release,
    )
    .await;
    if release {
        let _ = app.emit(pause::CHANGED_EVENT, ());
    }
    result
}

async fn copy_remote(
    records: &Path,
    root: &Path,
    project_id: &str,
    path: &str,
    parent: &Path,
) -> Result<()> {
    let exchange = Exchange::project(records, root).await?;
    let parent = parent.canonicalize().map_err(|_| IO)?;
    if parent.starts_with(root)
        || !diff(root, project_id, &exchange)
            .await?
            .iter()
            .any(|(k, p)| *k != 'A' && p == path)
    {
        return Err(CHANGED);
    }
    let bytes = download(root, project_id, path, &exchange).await?;
    let name = path.rsplit('/').next().ok_or(IO)?;
    use std::io::Write;
    fs::File::create_new(parent.join(format!("Overleaf-{name}")))
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| IO)
}

#[tauri::command]
pub(crate) async fn copy_remote_file(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    path: String,
    parent: PathBuf,
) -> Result<()> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    let records = pause::records_dir(&app)?;
    copy_remote(&records, &root, &project_id, &path, &parent).await
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DraftKind {
    Sync,
    Review,
}

// A draft is private to the checkout. Loading it never schedules a write.
#[tauri::command]
pub(crate) async fn sync_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: DraftKind,
    draft: Option<String>,
) -> Result<Option<String>> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    tokio::task::spawn_blocking(move || {
        linked_id(&root)?;
        let dir = history(&app, &root)?.dir;
        let (name, temp) = match kind {
            DraftKind::Sync => ("sync-draft.json", ".draft.tmp"),
            DraftKind::Review => ("review-draft.json", ".review-draft.tmp"),
        };
        let path = dir.join(name);
        if let Some(data) = draft {
            let tmp = dir.join(temp);
            fs::write(&tmp, data).map_err(|_| IO)?;
            fs::rename(tmp, path).map_err(|_| IO)?;
            return Ok(None);
        }
        match fs::read_to_string(path) {
            Ok(data) => Ok(Some(data)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(IO),
        }
    })
    .await
    .map_err(|_| IO)?
}

#[cfg(test)]
mod tests {
    use super::super::testing::{mock, Paper};
    use super::*;

    #[test]
    fn diff_handles_spaces_and_rejects_ambiguous_output() {
        let output = "A  appendix.tex\nD  images/a b.png\nM  main.tex\n\n3 file(s) differ from \"Sample\": 1 added, 1 modified, 1 remote-only\n";
        let files = differences(output).unwrap();
        assert_eq!(files[1], ('D', "images/a b.png".into()));
        assert!(differences(
            "No differences — local files match \"Sample\"\n  remote fetched now\n"
        )
        .unwrap()
        .is_empty());
        for path in [
            "../outside.tex",
            ".git/config",
            "dir/.env",
            "a\\b",
            "/root",
            "a//b",
        ] {
            assert!(!safe_path(path));
        }
        assert!(differences("M  file.tex\n").is_err());
        assert!(differences("unexpected").is_err());
        assert!(!super::super::command_label(&["edit", "--from", "private"]).contains("private"));
    }

    #[tokio::test]
    async fn no_baseline_no_deletions_and_no_binary_overwrites() {
        let root = std::env::temp_dir().join(format!("sync-guards-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut meta = Metadata {
            last_pull: None,
            remote_manifest: None,
        };
        let name = "main.tex".to_owned();
        fs::write(root.join(&name), "unsynced").unwrap();
        assert!(inspect(
            &root,
            &root,
            "sample",
            &meta,
            'M',
            name.clone(),
            &Exchange::test()
        )
        .await
        .unwrap()
        .blocked
        .is_some());
        meta.last_pull = Some("2026-01-01".into());
        meta.remote_manifest = Some(vec![name.clone()]);
        for (kind, path) in [('M', "main.tex"), ('A', "main.tex"), ('M', "plot.png")] {
            let exchange = Exchange::test();
            let file = inspect(&root, &root, "sample", &meta, kind, path.into(), &exchange)
                .await
                .unwrap();
            assert!(file.blocked.is_some());
        }
        assert_eq!(fs::read(root.join(name)).unwrap(), b"unsynced");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_remote_version_changes_and_unfinished_resolutions() {
        let file = |version| File {
            path: "main.tex".into(),
            base: Some("A".into()),
            local: Some("B".into()),
            remote: Some("C".into()),
            has_remote: true,
            version: Some(version),
            blocked: None,
        };
        let current = Comparison {
            project_id: "sample".into(),
            files: vec![file(4)],
        };
        let resolution = |v, s: &str| Resolution {
            file: file(v),
            text: s.into(),
        };
        assert!(validate(&current, &[resolution(4, "Merged")]).is_ok());
        assert!(validate(&current, &[resolution(3, "Merged")]).is_err());
        assert!(validate(&current, &[resolution(4, "<<<<<<< local\nB")]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_files_and_bases() {
        let root = std::env::temp_dir().join(format!("sync-links-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(&root, root.join(".olcli-base")).unwrap();
        assert!(local(&root, ".olcli-base/main.tex").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    const NOW: u64 = 1_000_000_000;
    const AT: u64 = NOW + 3_600_000;

    /// Sends the local copy of every file that has one, as the UI would for plain pushes.
    fn keep_local(current: &Comparison) -> Vec<Resolution> {
        current
            .files
            .iter()
            .filter(|f| f.blocked.is_none())
            .filter_map(|f| {
                Some(Resolution {
                    text: f.local.clone()?,
                    file: f.clone(),
                })
            })
            .collect()
    }

    async fn compared(paper: &Paper, now: u64) -> Result<Vec<Resolution>> {
        let dir = paper.history().dir;
        let current = compare_project(&paper.data, &dir, &paper.root, now).await?;
        Ok(keep_local(&current))
    }

    async fn run_sync(
        paper: &Paper,
        now: u64,
        id: &str,
        resolutions: Vec<Resolution>,
        release: bool,
    ) -> Result<()> {
        let state = paper.state();
        sync_project(
            &state,
            paper.opened(),
            &paper.data,
            now,
            id,
            resolutions,
            release,
        )
        .await
    }

    async fn scheduled(tag: &str) -> Paper {
        let paper = Paper::new(tag, tag);
        pause::set(&paper.data, &paper.root, Some(AT), NOW)
            .await
            .unwrap();
        paper
    }

    fn state_of(paper: &Paper, now: u64) -> Option<serde_json::Value> {
        let status = pause::status(&paper.data, &paper.root, now).unwrap();
        status.map(|s| serde_json::to_value(s).unwrap()["state"].clone())
    }

    fn refused<T>(result: Result<T>) -> bool {
        matches!(result, Err(BridgeError::Incognito))
    }

    #[tokio::test]
    async fn every_entry_point_refuses_a_paused_project() {
        use super::super::{actions, checkout, fetch_review, projects, sign_in, status};
        let paper = scheduled("paused").await;
        let (records, root) = (paper.data.clone(), paper.root.clone());
        let dir = paper.history().dir;
        let id = "paused";

        assert!(refused(
            compare_project(&records, &dir, &root, AT - 60_000).await
        ));
        assert!(refused(run_sync(&paper, AT, id, Vec::new(), false).await));
        assert!(refused(
            run_sync(&paper, AT - 60_000, id, Vec::new(), true).await
        ));
        let parent = std::env::temp_dir();
        assert!(refused(
            copy_remote(&records, &root, id, "main.tex", &parent).await
        ));
        assert!(refused(fetch_review(&records, &root).await));
        let action = actions::ReviewAction::Resolve {
            id: "thread".into(),
        };
        assert!(refused(
            actions::review_action(&records, &root, id, action).await
        ));
        let open = Some(root.as_path());
        assert!(refused(status(&records, open, NOW).await));
        assert!(refused(sign_in(&records, open, NOW).await));
        assert!(refused(projects(&records, open, NOW).await));
        let empty = paper.folder("download", "elsewhere");
        fs::remove_file(empty.join(".olcli.json")).unwrap();
        assert!(refused(
            checkout::download_project(&records, &empty, id).await
        ));
        assert!(paper.log().is_empty());
        assert!(!mock().join("olcli.log").exists());

        // Another project still syncs while this one is paused.
        let other = Paper::new("unpaused", "unpaused");
        let other_dir = other.history().dir;
        let current = compare_project(&records, &other_dir, &other.root, NOW)
            .await
            .unwrap();
        let state = other.state();
        sync_project(
            &state,
            other.opened(),
            &records,
            NOW,
            "unpaused",
            keep_local(&current),
            false,
        )
        .await
        .unwrap();
        assert_eq!(other.writes(), 1);
        assert_eq!(other.overleaf("main.tex"), "edit\n");
        assert!(paper.log().is_empty());
        other.remove();
        paper.remove();
    }

    #[tokio::test]
    async fn a_schedule_releases_once_and_only_after_its_deadline() {
        let paper = scheduled("release").await;
        let early = AT - 60_000;
        let mut last = None;
        assert_eq!(
            pause::tick(&paper.data, &paper.root, early, &mut last).unwrap(),
            pause::Tick::Idle
        );
        assert!(refused(compared(&paper, early).await));
        assert!(refused(
            run_sync(&paper, early, "release", Vec::new(), true).await
        ));
        assert!(paper.log().is_empty());

        assert_eq!(
            pause::tick(&paper.data, &paper.root, AT, &mut last).unwrap(),
            pause::Tick::Due
        );
        let resolutions = compared(&paper, AT).await.unwrap();
        run_sync(&paper, AT, "release", resolutions, true)
            .await
            .unwrap();
        assert_eq!(paper.writes(), 1);
        assert_eq!(paper.overleaf("main.tex"), "edit\n");
        assert_eq!(state_of(&paper, AT), None);

        let calls = paper.log().len();
        assert!(refused(
            run_sync(&paper, AT, "release", Vec::new(), true).await
        ));
        assert_eq!(paper.log().len(), calls);
        paper.remove();
    }

    #[tokio::test]
    async fn turning_off_without_sending_cancels_a_release_in_progress() {
        let paper = scheduled("cancelled").await;
        let resolutions = compared(&paper, AT).await.unwrap();
        pause::end(&paper.data, &paper.root).await.unwrap();
        assert!(refused(
            run_sync(&paper, AT, "cancelled", resolutions, true).await
        ));
        assert_eq!(paper.writes(), 0);
        paper.remove();
    }

    #[tokio::test]
    async fn an_interrupted_release_is_blocked_after_a_restart() {
        let paper = scheduled("restart").await;
        let release = Exchange::release(&paper.data, &paper.root, AT)
            .await
            .unwrap();
        release.spend().unwrap();
        drop(release);
        assert_eq!(state_of(&paper, AT), Some("blocked".into()));
        let status = pause::status(&paper.data, &paper.root, AT).unwrap();
        assert!(serde_json::to_string(&status)
            .unwrap()
            .contains("interrupted"));
        assert_eq!(
            pause::tick(&paper.data, &paper.root, AT, &mut None).unwrap(),
            pause::Tick::Idle
        );
        assert!(refused(
            run_sync(&paper, AT, "restart", Vec::new(), true).await
        ));
        assert!(paper.log().is_empty());
        paper.remove();
    }

    #[tokio::test]
    async fn a_failure_while_writing_blocks_without_retrying() {
        let paper = Paper::new("midwrite", "midwrite");
        paper.file("other.tex", Some("base\n"), Some("base\n"), Some("more\n"));
        pause::set(&paper.data, &paper.root, Some(AT), NOW)
            .await
            .unwrap();
        paper.mark("fail-write", "other.tex");
        let resolutions = compared(&paper, AT).await.unwrap();
        assert!(matches!(
            run_sync(&paper, AT, "midwrite", resolutions, true).await,
            Err(BridgeError::SyncInterrupted { completed: 1, .. })
        ));
        assert_eq!(paper.overleaf("other.tex"), "base\n");
        assert_eq!(state_of(&paper, AT), Some("blocked".into()));
        paper.unmark("fail-write");
        let calls = paper.log().len();
        assert_eq!(
            pause::tick(&paper.data, &paper.root, AT + 60_000, &mut None).unwrap(),
            pause::Tick::Idle
        );
        assert!(refused(compared(&paper, AT).await));
        assert!(refused(
            run_sync(&paper, AT, "midwrite", Vec::new(), true).await
        ));
        assert_eq!(paper.log().len(), calls);
        paper.remove();
    }

    #[tokio::test]
    async fn failures_before_writing_stay_scheduled_and_succeed_later() {
        let paper = scheduled("offline").await;
        paper.mark("offline", "");
        assert!(matches!(
            compared(&paper, AT).await,
            Err(BridgeError::Failed { .. })
        ));
        assert!(matches!(
            run_sync(&paper, AT, "offline", Vec::new(), true).await,
            Err(BridgeError::Failed { .. })
        ));
        assert_eq!(state_of(&paper, AT), Some("overdue".into()));
        paper.unmark("offline");

        // An edit made between comparing and applying waits for the next attempt.
        let resolutions = compared(&paper, AT).await.unwrap();
        fs::write(paper.root.join("main.tex"), "later\n").unwrap();
        assert!(run_sync(&paper, AT, "offline", resolutions, true)
            .await
            .is_err());
        assert_eq!(paper.writes(), 0);
        assert_eq!(state_of(&paper, AT), Some("overdue".into()));

        let resolutions = compared(&paper, AT).await.unwrap();
        run_sync(&paper, AT, "offline", resolutions, true)
            .await
            .unwrap();
        assert_eq!(paper.writes(), 1);
        assert_eq!(paper.overleaf("main.tex"), "later\n");
        assert_eq!(state_of(&paper, AT), None);
        paper.remove();
    }

    #[tokio::test]
    async fn anything_needing_review_stops_the_release_before_any_write() {
        for case in ["missing", "new", "figure", "conflict"] {
            let paper = Paper::new(case, case);
            match case {
                "missing" => {
                    paper.file("other.tex", Some("base\n"), Some("base\n"), Some("more\n"))
                }
                "new" => paper.file("new.tex", None, None, Some("new\n")),
                "figure" => paper.file("plot.png", None, Some("old"), Some("new")),
                _ => paper.file("main.tex", None, Some("theirs\n"), None),
            }
            pause::set(&paper.data, &paper.root, Some(AT), NOW)
                .await
                .unwrap();
            let mut resolutions = compared(&paper, AT).await.unwrap();
            match case {
                "missing" => resolutions.truncate(1),
                "conflict" => resolutions.clear(),
                // The UI leaves these out on purpose.
                "new" => resolutions.retain(|r| r.file.remote.is_some()),
                _ => (),
            }
            assert!(run_sync(&paper, AT, case, resolutions, true).await.is_err());
            assert_eq!(paper.writes(), 0, "{case}");
            assert_eq!(state_of(&paper, AT), Some("blocked".into()), "{case}");
            paper.remove();
        }
    }

    #[tokio::test]
    async fn a_changed_link_or_moved_folder_stops_the_release() {
        for case in ["relinked", "moved"] {
            let mut paper = scheduled(case).await;
            let resolutions = compared(&paper, AT).await.unwrap();
            let calls = paper.log().len();
            if case == "relinked" {
                paper.link("other");
            } else {
                let moved = paper.root.with_file_name("moved");
                fs::rename(&paper.root, &moved).unwrap();
                paper.root = moved;
            }
            assert!(refused(run_sync(&paper, AT, case, resolutions, true).await));
            assert_eq!(paper.log().len(), calls, "{case}");
            assert_eq!(state_of(&paper, AT), Some("blocked".into()), "{case}");
            paper.remove();
        }
    }

    #[tokio::test]
    async fn remote_only_files_and_nothing_to_send_do_not_need_review() {
        let paper = Paper::new("pull", "pull");
        paper.file("other.tex", None, Some("theirs\n"), None);
        pause::set(&paper.data, &paper.root, Some(AT), NOW)
            .await
            .unwrap();
        let resolutions = compared(&paper, AT).await.unwrap();
        run_sync(&paper, AT, "pull", resolutions, true)
            .await
            .unwrap();
        assert_eq!(paper.writes(), 1);
        assert!(!paper.root.join("other.tex").exists());

        fs::remove_file(paper.remote.join("other.tex")).unwrap();
        pause::set(&paper.data, &paper.root, Some(AT), NOW)
            .await
            .unwrap();
        assert!(compared(&paper, AT).await.unwrap().is_empty());
        run_sync(&paper, AT, "pull", Vec::new(), true)
            .await
            .unwrap();
        assert_eq!(paper.writes(), 1);
        assert_eq!(state_of(&paper, AT), None);
        paper.remove();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_releases_at_once_write_once() {
        let paper = scheduled("race").await;
        let resolutions = || async { compared(&paper, AT).await.unwrap() };
        let state = std::sync::Arc::new(paper.state());
        let release = |resolutions| {
            let (state, opened, records) = (state.clone(), paper.opened(), paper.data.clone());
            tokio::spawn(async move {
                sync_project(&state, opened, &records, AT, "race", resolutions, true).await
            })
        };
        let (first, second) = (resolutions().await, resolutions().await);
        let (first, second) = tokio::join!(release(first), release(second));
        let results = [first.unwrap(), second.unwrap()];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(results.into_iter().any(refused));
        assert_eq!(paper.writes(), 1);
        paper.remove();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_running_sync_finishes_before_the_project_counts_as_private() {
        for release in [false, true] {
            let tag = if release { "busy-release" } else { "busy-sync" };
            let paper = Paper::new(tag, tag);
            let (records, root) = (paper.data.clone(), paper.root.clone());
            if release {
                pause::set(&records, &root, Some(AT), NOW).await.unwrap();
            }
            let resolutions = compared(&paper, AT).await.unwrap();
            paper.mark("hang", "");
            let syncing = tokio::spawn({
                let (state, opened, records) = (paper.state(), paper.opened(), records.clone());
                async move {
                    sync_project(&state, opened, &records, AT, tag, resolutions, release).await
                }
            });
            for _ in 0..500 {
                if paper.writes() == 1 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            assert_eq!(paper.writes(), 1);
            let enabling = tokio::spawn({
                let (records, root) = (records.clone(), root.clone());
                async move { pause::set(&records, &root, None, AT).await }
            });
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            if release {
                // The schedule can't be changed from under a running release.
                assert!(enabling.await.unwrap().is_err());
                assert!(pause::end(&records, &root).await.is_err());
                assert!(pause::make_due(&records, &root, AT).await.is_err());
                assert_eq!(state_of(&paper, AT), Some("running".into()));
                paper.unmark("hang");
                syncing.await.unwrap().unwrap();
                assert_eq!(state_of(&paper, AT), None);
            } else {
                assert!(!enabling.is_finished());
                assert_eq!(state_of(&paper, AT), None);
                paper.unmark("hang");
                syncing.await.unwrap().unwrap();
                enabling.await.unwrap().unwrap();
                assert_eq!(state_of(&paper, AT), Some("private".into()));
            }
            paper.remove();
        }
    }
}
