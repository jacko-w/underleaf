//! Private, readable snapshots. Only published numeric directories are versions.
pub(crate) mod history;

use crate::overleaf_bridge::{checkout, Review};
use crate::{err, AppState, CmdResult};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};
use walkdir::WalkDir;

const KEEP: usize = 20;
static WRITER: Mutex<()> = Mutex::new(());
static CACHE_WRITER: Mutex<()> = Mutex::new(());

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    created: u64,
    reviewed: Option<u64>,
    files: Vec<PathBuf>,
    digest: String,
    review_digest: Option<String>,
    pulled: bool,
    #[serde(default)]
    before_restore: bool,
    /// Since the version before it. Filled in when history is first looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    changes: Option<Vec<Change>>,
}

/// What a version did to one file: "Added", "Edited" or "Removed".
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(crate) struct Change {
    path: PathBuf,
    action: String,
}

#[derive(Clone)]
pub(crate) struct History {
    root: PathBuf,
    pub(crate) dir: PathBuf,
}

impl History {
    pub(crate) fn open(app: &AppHandle, root: &Path) -> Result<Self> {
        Self::at(&app.path().app_local_data_dir()?, root)
    }

    pub(crate) fn at(data: &Path, root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let current = data.join("backups");
        let previous = data.with_file_name("me.aliperti.texcraft").join("backups");
        for base in [&current, &previous] {
            ensure!(
                !base.starts_with(&root) && !root.starts_with(base),
                "Choose a project outside backup storage."
            );
        }
        let id = checkout::linked_id(&root).ok();
        let key = Sha256::digest(serde_json::to_vec(&(&root, id))?);
        // Keep existing histories, cached reviews and pending sync drafts together.
        let key = format!("{key:x}");
        let mut dir = current.join(&key);
        let legacy = previous.join(&key);
        if !dir.try_exists()? && legacy.is_dir() && !legacy.is_symlink() {
            dir = legacy;
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir)?;
        let dir = dir.canonicalize()?;
        ensure!(!dir.starts_with(&root), "Cannot back up into the project.");
        Ok(Self { root, dir })
    }

    #[cfg(test)]
    pub(crate) fn cache(&self, review: &Review) -> Result<()> {
        self.cache_bytes(&serde_json::to_vec_pretty(review)?)
    }

    pub(crate) fn cache_bytes(&self, bytes: &[u8]) -> Result<()> {
        let _lock = CACHE_WRITER.lock().unwrap();
        let temp = self.dir.join(".review.tmp");
        fs::write(&temp, bytes)?;
        fs::rename(temp, self.dir.join("review.json"))?;
        Ok(())
    }

    pub(crate) fn review(&self) -> Result<Option<Review>> {
        let path = self.dir.join("review.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&fs::read(path)?)?))
    }

    fn versions(&self) -> Result<Vec<Version>> {
        let mut versions = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let Ok(id) = entry.file_name().to_string_lossy().parse::<u64>() else {
                continue;
            };
            let path = entry.path().join("snapshot.json");
            // Keep other versions recoverable if a manifest is damaged.
            let Ok(data) = fs::read(path) else { continue };
            let Ok(version) = serde_json::from_slice::<Version>(&data) else {
                continue;
            };
            if version.created == id {
                versions.push(version);
            }
        }
        versions.sort_by_key(|v| std::cmp::Reverse(v.created));
        Ok(versions)
    }

    /// The versions, newest first, each with what changed since the one before it.
    fn timeline(&self) -> Result<Vec<Version>> {
        let _lock = WRITER.lock().unwrap();
        let mut versions = self.versions()?;
        let read =
            |id: u64| contents_with_hashes(&self.dir.join(id.to_string()).join("project")).ok();
        // The older of one pair is the newer of the next, so each is read once.
        let mut older: Option<(u64, TreeSnapshot)> = None;
        for i in 0..versions.len().saturating_sub(1) {
            if versions[i].changes.is_some() {
                continue;
            }
            let id = versions[i].created;
            let new = match older.take() {
                Some((known, tree)) if known == id => Some(tree),
                _ => read(id),
            };
            let before = versions[i + 1].created;
            let (Some(new), Some(old)) = (new, read(before)) else {
                continue;
            };
            versions[i].changes = Some(changes(&old, &new));
            older = Some((before, old));
            // Only a convenience: without it the comparison is made again next time.
            let dir = self.dir.join(id.to_string());
            let temp = dir.join(".snapshot.tmp");
            if fs::write(&temp, serde_json::to_vec_pretty(&versions[i])?).is_ok() {
                let _ = fs::rename(temp, dir.join("snapshot.json"));
            }
        }
        Ok(versions)
    }

    pub(crate) async fn sync_snapshot(self, verified: bool) -> CmdResult<()> {
        tokio::task::spawn_blocking(move || self.capture(verified).map_err(err))
            .await
            .map_err(err)?
    }

    pub(crate) fn capture(&self, pulled: bool) -> Result<()> {
        let _lock = WRITER.lock().unwrap();
        self.save_version(pulled, None)
    }

    fn save_version(&self, pulled: bool, before_restore: Option<&str>) -> Result<()> {
        let versions = self.versions()?;
        let review = self.review().unwrap_or_default();
        let reviewed = review.as_ref().map(|r| r.refreshed);
        // A focus refresh alone shouldn't displace an older manuscript.
        let review_digest = review.as_ref().map(Review::content_digest);
        let (files, digest) = contents(&self.root)?;
        if let Some(expected) = before_restore {
            ensure!(
                digest == expected,
                "Your files changed. Reopen version history to compare again."
            );
        } else if !pulled
            && versions
                .first()
                .is_some_and(|v| v.digest == digest && v.review_digest == review_digest)
        {
            return Ok(());
        }
        let created = now().max(versions.first().map_or(0, |v| v.created + 1));
        let version = Version {
            created,
            reviewed,
            review_digest,
            files,
            digest,
            pulled,
            before_restore: before_restore.is_some(),
            changes: None,
        };
        let stage = self.dir.join(".pending");
        if stage.try_exists()? {
            fs::remove_dir_all(&stage)?;
        }
        fs::create_dir(&stage)?;
        copy_project(&self.root, &stage, &version)?;
        if let Some(review) = review {
            fs::write(
                stage.join("review.json"),
                serde_json::to_vec_pretty(&review)?,
            )?;
        }
        fs::write(
            stage.join("snapshot.json"),
            serde_json::to_vec_pretty(&version)?,
        )?;
        fs::rename(stage, self.dir.join(created.to_string()))?;

        let protected = versions
            .iter()
            .find(|v| v.pulled && !pulled)
            .map(|v| v.created);
        for old in versions.iter().skip(KEEP - 1) {
            if Some(old.created) != protected {
                fs::remove_dir_all(self.dir.join(old.created.to_string()))?;
            }
        }
        Ok(())
    }

    fn export(&self, id: u64, parent: &Path) -> Result<PathBuf> {
        let _lock = WRITER.lock().unwrap();
        let parent = parent.canonicalize()?;
        ensure!(
            !parent.starts_with(&self.root) && !parent.starts_with(self.dir.parent().unwrap()),
            "Choose a folder outside the project and backup storage."
        );
        let version = self.version(id)?;
        let source = self.dir.join(id.to_string());
        let dest = parent.join(format!("Recovered-{id}"));
        fs::create_dir(&dest)?;
        let result = (|| -> Result<()> {
            copy_project(&source.join("project"), &dest, &version)?;
            if let Some(review) = self.saved_review(&version)? {
                fs::write(
                    dest.join("review.json"),
                    serde_json::to_vec_pretty(&review)?,
                )?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&dest);
            return Err(error);
        }
        Ok(dest)
    }
}

pub(super) struct TreeSnapshot {
    pub(super) files: Vec<PathBuf>,
    pub(super) hashes: HashMap<PathBuf, [u8; 32]>,
    pub(super) digest: String,
}

fn contents(root: &Path) -> Result<(Vec<PathBuf>, String)> {
    let snap = contents_with_hashes(root)?;
    Ok((snap.files, snap.digest))
}

/// Files and folders that are never copied: hidden ones, build output and common key files.
pub(crate) fn private_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with('.')
        || matches!(
            name.as_str(),
            "node_modules"
                | "target"
                | "build"
                | "id_rsa"
                | "id_ed25519"
                | "credentials.json"
                | "cookies.txt"
                | "cookies.json"
        )
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

pub(super) fn contents_with_hashes(root: &Path) -> Result<TreeSnapshot> {
    let mut files = Vec::new();
    let mut hashes = HashMap::new();
    let mut digest = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let entries = WalkDir::new(root)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !private_name(&e.file_name().to_string_lossy()));
    for entry in entries {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().strip_prefix(root)?;
        let mut file = fs::File::open(entry.path())?;
        digest.update(serde_json::to_vec(path)?);
        digest.update(file.metadata()?.len().to_le_bytes());
        let mut per_file = Sha256::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
            per_file.update(&buf[..n]);
        }
        let rel = path.to_owned();
        hashes.insert(rel.clone(), per_file.finalize().into());
        files.push(rel);
    }
    Ok(TreeSnapshot {
        files,
        hashes,
        digest: format!("{:x}", digest.finalize()),
    })
}

fn changes(old: &TreeSnapshot, new: &TreeSnapshot) -> Vec<Change> {
    let paths: BTreeSet<_> = old.files.iter().chain(&new.files).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let action = match (old.hashes.get(path), new.hashes.get(path)) {
                (None, _) => "Added",
                (_, None) => "Removed",
                (old, new) if old != new => "Edited",
                _ => return None,
            };
            Some(Change {
                path: path.clone(),
                action: action.into(),
            })
        })
        .collect()
}

fn copy_project(root: &Path, dest: &Path, version: &Version) -> Result<()> {
    let project = dest.join("project");
    fs::create_dir(&project)?;
    for path in &version.files {
        ensure!(
            path.components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "Invalid backup path."
        );
        let from = root.join(path);
        ensure!(
            from.canonicalize()? == from,
            "A project file was replaced by a link."
        );
        let to = project.join(path);
        fs::create_dir_all(to.parent().unwrap())?;
        fs::copy(from, to)?;
    }
    ensure!(
        contents(&project)? == (version.files.clone(), version.digest.clone()),
        "Files changed during backup or recovery. Try again."
    );
    Ok(())
}

#[tauri::command]
pub(crate) async fn cached_review(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Option<Review>> {
    let root = state.open_root().ok_or("No open project")?;
    tokio::task::spawn_blocking(move || {
        History::open(&app, &root)
            .map_err(err)?
            .review()
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn local_backups(
    app: AppHandle,
    state: State<'_, AppState>,
    capture: bool,
) -> CmdResult<Vec<Version>> {
    let root = state.open_root().ok_or("No open project")?;
    tokio::task::spawn_blocking(move || {
        let history = History::open(&app, &root).map_err(err)?;
        if capture {
            history.capture(false).map_err(err)?;
        }
        history.timeline().map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn export_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    parent: PathBuf,
) -> CmdResult<PathBuf> {
    let root = state.open_root().ok_or("No open project")?;
    tokio::task::spawn_blocking(move || {
        History::open(&app, &root)
            .map_err(err)?
            .export(id, &parent)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sample(name: &str) -> (PathBuf, History) {
        let temp =
            std::env::temp_dir().join(format!("underleaf-{name}-{}-{}", std::process::id(), now()));
        let root = temp.join("paper");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("main.tex"), "first").unwrap();
        let history = History::at(&temp.join("underleaf"), &root).unwrap();
        (temp, history)
    }

    #[test]
    fn rebrand_keeps_existing_history_and_starts_new_projects_separately() -> Result<()> {
        let (temp, history) = sample("branding");
        let current = temp.join("underleaf");
        let legacy = temp.join("me.aliperti.texcraft");
        fs::rename(&current, &legacy)?;
        let reopened = History::at(&current, &history.root)?;
        assert_eq!(
            reopened.dir,
            legacy
                .join("backups")
                .join(history.dir.file_name().unwrap())
                .canonicalize()?
        );
        let other = temp.join("other");
        fs::create_dir(&other)?;
        assert!(History::at(&current, &other)?
            .dir
            .starts_with(current.canonicalize()?));
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    #[test]
    fn restart_preserves_review_and_recovers_files_without_relinking() {
        let (temp, local) = sample("restart");
        let root = &local.root;
        fs::write(
            root.join(".olcli.json"),
            r#"{"projectId":"test","projectName":"Example"}"#,
        )
        .unwrap();
        let history = History::at(&temp.join("underleaf"), root).unwrap();
        for dir in ["figures", ".texcraft", ".git", ".olcli-base"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("data"), [0, 255]).unwrap();
        }
        fs::write(root.join(".env"), "excluded").unwrap();
        fs::write(root.join("refs.bib"), "book").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join(".env"), root.join("link")).unwrap();
        let mut review: Review =
            serde_json::from_str(include_str!("../../../fixtures/olcli/comments_list.json"))
                .unwrap();
        review.refreshed = 100;
        history.cache(&review).unwrap();
        history.capture(false).unwrap();
        review.refreshed = 200;
        history.cache(&review).unwrap();
        history.capture(false).unwrap();
        assert_eq!(history.versions().unwrap().len(), 1);
        fs::write(root.join("main.tex"), "new local edits").unwrap();
        let reopened = History::at(&temp.join("underleaf"), root).unwrap();
        assert_eq!(reopened.review().unwrap().unwrap().refreshed, 200);
        assert!(local.review().unwrap().is_none());
        let old = &reopened.versions().unwrap()[0];
        assert_eq!(old.files.len(), 3);
        assert!(reopened.export(old.created, root).is_err());
        let restored = reopened.export(old.created, &temp).unwrap();
        assert!(reopened.export(old.created, &temp).is_err());
        let project = restored.join("project");
        assert_eq!(fs::read(project.join("figures/data")).unwrap(), [0, 255]);
        assert_eq!(fs::read(project.join("main.tex")).unwrap(), b"first");
        assert_eq!(fs::read(root.join("main.tex")).unwrap(), b"new local edits");
        assert!(!project.join(".olcli.json").exists());
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(restored.join("review.json")).unwrap()).unwrap();
        assert_eq!(saved["refreshed"], 100);
        assert_eq!(saved["comments"][0]["messages"][0]["content"], "Which sky?");
        assert_eq!(saved["changes"][0]["kind"], "insert");
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn interrupted_snapshot_and_damaged_copy_leave_previous_version_usable() {
        let (temp, history) = sample("interrupted");
        history.capture(false).unwrap();
        fs::create_dir(history.dir.join(".pending")).unwrap();
        assert_eq!(history.versions().unwrap().len(), 1);
        fs::write(history.root.join("main.tex"), "second").unwrap();
        history.capture(false).unwrap();
        let versions = history.versions().unwrap();
        let latest = versions[0].created;
        fs::write(
            history
                .dir
                .join(latest.to_string())
                .join("project/main.tex"),
            "damaged",
        )
        .unwrap();
        assert!(history.export(latest, &temp).is_err());
        assert!(history.export(versions[1].created, &temp).is_ok());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires pdflatex"]
    fn restored_paper_compiles_offline() -> Result<()> {
        let (temp, history) = sample("compile");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/fixture");
        for file in [
            "main.tex",
            "refs.bib",
            "chapters/method.tex",
            "figures/leaf.png",
        ] {
            let dest = history.root.join(file);
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::copy(fixture.join(file), dest)?;
        }
        history.capture(false)?;
        let recovered = history.export(history.versions()?[0].created, &temp)?;
        let project = recovered.join("project");
        let output = std::process::Command::new("pdflatex")
            .args([
                "-no-shell-escape",
                "-halt-on-error",
                "-interaction=batchmode",
                "main.tex",
            ])
            .current_dir(&project)
            .output()?;
        assert!(output.status.success());
        assert!(project.join("main.pdf").is_file());
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    #[test]
    fn the_timeline_says_what_each_version_changed() {
        let (temp, history) = sample("timeline");
        fs::write(history.root.join("notes.tex"), "notes").unwrap();
        history.capture(false).unwrap();
        fs::write(history.root.join("main.tex"), "second").unwrap();
        fs::write(history.root.join("refs.bib"), "book").unwrap();
        fs::remove_file(history.root.join("notes.tex")).unwrap();
        history.capture(false).unwrap();
        let said = |version: &Version| {
            let changes = version.changes.as_ref()?;
            let line = |c: &Change| format!("{} {}", c.action, c.path.display());
            Some(changes.iter().map(line).collect::<Vec<_>>())
        };
        let versions = history.timeline().unwrap();
        let expected = ["Edited main.tex", "Removed notes.tex", "Added refs.bib"];
        assert_eq!(said(&versions[0]).unwrap(), expected);
        // Nothing came before the first, and what was worked out is kept.
        assert_eq!(said(&versions[1]), None);
        assert_eq!(said(&history.versions().unwrap()[0]).unwrap(), expected);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn pruning_protects_the_last_download() {
        let (temp, history) = sample("prune");
        history.capture(true).unwrap();
        for i in 0..KEEP + 2 {
            fs::write(history.root.join("main.tex"), i.to_string()).unwrap();
            history.capture(false).unwrap();
        }
        let versions = history.versions().unwrap();
        assert_eq!(versions.len(), KEEP + 1);
        assert!(versions.last().unwrap().pulled);
        fs::remove_dir_all(temp).unwrap();
    }
}
