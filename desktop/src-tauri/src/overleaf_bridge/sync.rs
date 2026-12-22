//! Explicit, version-checked text sync. Bulk olcli sync may replace a document
//! with an upload, and even its dry run can write to the working directory.
use super::{checkout::linked_id, read_json, run, AppState, BridgeError, Result};
use crate::backups::History;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};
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

#[derive(Clone, Serialize)]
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

async fn diff(root: &Path, id: &str) -> Result<Vec<(char, String)>> {
    if linked_id(root)? != id {
        return Err(CHANGED);
    }
    let bytes = run(&["diff", "--name-only", "--", id, "."], Some(root)).await?;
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

async fn download(root: &Path, id: &str, path: &str) -> Result<Vec<u8>> {
    run(&["download", "--output", "-", "--", path, id], Some(root)).await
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
        file.remote = Some(text(download(root, id, path).await?)?);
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

async fn compare(root: &Path, dir: &Path, id: &str) -> Result<Comparison> {
    let differences = diff(root, id).await?;
    // A timed-out edit may already have landed. Only advance its base if
    // a fresh read confirms equality. Never replay a write during comparison.
    let pending = dir.join("unconfirmed");
    if let Ok(path) = fs::read_to_string(&pending) {
        if safe_path(&path) && source(&path) && !differences.iter().any(|(_, p)| p == &path) {
            if let Some(value) = local(root, &path)? {
                if text(download(root, id, &path).await?)? == value && linked_id(root)? == id {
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
        files.push(inspect(root, dir, id, &meta, kind, path).await?);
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

async fn apply(project: &Project, dir: &Path, id: &str, resolution: &Resolution) -> Result<()> {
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
        let sent = run(&args, Some(root)).await;
        let _ = fs::remove_file(from);
        let _ = fs::remove_file(base);
        sent?;
        // Confirm the pushed text landed intact on Overleaf (skip for pull-only files).
        if text(download(root, id, path).await?)? != *result {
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

#[tauri::command]
pub(crate) async fn compare_overleaf(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Comparison> {
    let _guard = SYNC.lock().await;
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    let id = linked_id(&root)?;
    let storage = history(&app, &root)?;
    let comparison = compare(&root, &storage.dir, &id).await?;
    *LAST_COMPARISON.lock().await = Some((root, comparison.clone()));
    Ok(comparison)
}

fn validate(current: &Comparison, resolutions: &[Resolution]) -> Result<()> {
    if resolutions.is_empty()
        || resolutions.iter().any(|r| {
            r.file.blocked.is_some()
                || !current.files.contains(&r.file)
                || r.text.contains('\0')
                || r.text.len() as u64 > MAX_TEXT_FILE_BYTES
                || r.text
                    .lines()
                    .any(|s| s.starts_with("<<<<<<<") || s.starts_with(">>>>>>>") || s == "=======")
        })
    {
        return Err(CHANGED);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn sync_overleaf(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    resolutions: Vec<Resolution>,
) -> Result<()> {
    let _guard = SYNC.lock().await;
    let _compile = state.compile_lock.lock().await;
    let project = state.project().map_err(|_| BridgeError::NoProject)?;
    let root = project.root();
    let storage = history(&app, root)?;
    // Reuse the just-completed comparison instead of re-downloading and re-probing every file;
    // local files are verified against disk below and Overleaf enforces `--expected-version`.
    let cached = LAST_COMPARISON
        .lock()
        .await
        .take()
        .filter(|(cached_root, c)| cached_root == root && c.project_id == project_id)
        .map(|(_, c)| c);
    let current = match cached {
        Some(c) => c,
        None => compare(root, &storage.dir, &project_id).await?,
    };
    validate(&current, &resolutions)?;
    for resolution in &resolutions {
        unchanged(root, &project_id, &resolution.file)?;
    }
    storage.clone().sync_snapshot(false).await.map_err(|_| IO)?;
    let pending = storage.dir.join("unconfirmed");
    for (completed, resolution) in resolutions.iter().enumerate() {
        if state.open_root().as_deref() != Some(root) {
            return Err(CHANGED);
        }
        fs::write(&pending, &resolution.file.path).map_err(|_| IO)?;
        if let Err(reason) = apply(&project, &storage.dir, &project_id, resolution).await {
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
        let remaining = diff(root, &project_id).await?;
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
pub(crate) async fn copy_remote_file(
    state: State<'_, AppState>,
    project_id: String,
    path: String,
    parent: PathBuf,
) -> Result<()> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    let parent = parent.canonicalize().map_err(|_| IO)?;
    if parent.starts_with(&root)
        || !diff(&root, &project_id)
            .await?
            .iter()
            .any(|(k, p)| *k != 'A' && p == &path)
    {
        return Err(CHANGED);
    }
    let bytes = download(&root, &project_id, &path).await?;
    let name = path.rsplit('/').next().ok_or(IO)?;
    use std::io::Write;
    fs::File::create_new(parent.join(format!("Overleaf-{name}")))
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| IO)
}

// A draft is private to the checkout. Loading it never schedules a write.
#[tauri::command]
pub(crate) async fn sync_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    draft: Option<String>,
) -> Result<Option<String>> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    tokio::task::spawn_blocking(move || {
        linked_id(&root)?;
        let dir = history(&app, &root)?.dir;
        let path = dir.join("sync-draft.json");
        if let Some(data) = draft {
            let tmp = dir.join(".draft.tmp");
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
        assert!(inspect(&root, &root, "sample", &meta, 'M', name.clone())
            .await
            .unwrap()
            .blocked
            .is_some());
        meta.last_pull = Some("2026-01-01".into());
        meta.remote_manifest = Some(vec![name.clone()]);
        for (kind, path) in [('M', "main.tex"), ('A', "main.tex"), ('M', "plot.png")] {
            let file = inspect(&root, &root, "sample", &meta, kind, path.into())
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
}
