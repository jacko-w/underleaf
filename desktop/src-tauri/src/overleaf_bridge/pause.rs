//! Local-only ("incognito") mode, and the gate in front of every Overleaf exchange.
//!
//! Records live in app data, outside any project, so nothing that can write project files
//! can lift a pause or authorise a sync. Running olcli takes an [`Exchange`], which only
//! this module hands out.

use super::{checkout::linked_id, BridgeError, Result};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const RECORDS: &str = "incognito.json";
const LOCK: &str = "incognito.lock";
pub(crate) const CHANGED_EVENT: &str = "incognito://changed";
const DUE_EVENT: &str = "incognito://due";
const RETRY_AFTER_MS: u64 = 60_000;
const RELINKED: &str = "The folder or Overleaf link changed. Schedule again.";
const INTERRUPTED: &str = "The last sync was interrupted. Compare before retrying.";
const UNREADABLE: &str = "Underleaf can’t read its local-only settings, so all Overleaf exchange is paused. Repair or remove incognito.json in Underleaf’s app data.";
const STORAGE: BridgeError = BridgeError::Folder {
    message: "Could not safely save the local-only settings. Check access and free space.",
};
const BUSY: BridgeError = BridgeError::Folder {
    message: "A sync is running. Try again when it has finished.",
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
struct Record {
    root: PathBuf,
    project_id: String,
    since: u64,
    release: Option<Release>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Release {
    /// Epoch milliseconds.
    at: u64,
    state: ReleaseState,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ReleaseState {
    Scheduled,
    Running,
    Blocked { reason: String },
}

impl Record {
    fn matches(&self, root: &Path, id: Option<&str>) -> bool {
        self.root == root || id == Some(self.project_id.as_str())
    }

    fn exact(&self, root: &Path, id: Option<&str>) -> bool {
        self.root == root && id == Some(self.project_id.as_str())
    }
}

/// The pause covering this folder or Overleaf project, so moving or relinking never lifts it.
fn find<'a>(records: &'a [Record], root: &Path, id: Option<&str>) -> Option<&'a Record> {
    records
        .iter()
        .find(|r| r.exact(root, id))
        .or_else(|| records.iter().find(|r| r.matches(root, id)))
}

/// A release needs one unambiguous, due schedule for exactly this folder and link.
fn authorised(records: &[Record], root: &Path, id: Option<&str>, now: u64) -> bool {
    let mut matching = records.iter().filter(|r| r.matches(root, id));
    let (Some(record), None) = (matching.next(), matching.next()) else {
        return false;
    };
    record.exact(root, id)
        && matches!(&record.release, Some(Release { at, state: ReleaseState::Scheduled }) if now >= *at)
}

/// Updates schedules that can't be trusted any more. Only valid while no release is running.
/// `releasing` means a due schedule is about to be acted on, so any mismatch blocks it.
fn reconcile(records: &mut [Record], root: &Path, id: Option<&str>, releasing: bool) {
    let ambiguous = records.iter().filter(|r| r.matches(root, id)).count() > 1;
    for record in records.iter_mut().filter(|r| r.matches(root, id)) {
        let here = record.root == root;
        let moved = !here && !record.root.exists();
        let mismatch = ambiguous || !record.exact(root, id);
        if let Some(release) = &mut record.release {
            let reason = match release.state {
                ReleaseState::Running => Some(INTERRUPTED),
                ReleaseState::Scheduled if mismatch && (releasing || here || moved) => {
                    Some(RELINKED)
                }
                _ => None,
            };
            if let Some(reason) = reason {
                release.state = ReleaseState::Blocked {
                    reason: reason.into(),
                };
            }
        }
        if moved || (releasing && !here) {
            record.root = root.to_owned();
        }
    }
}

fn load(dir: &Path) -> Result<Vec<Record>> {
    let unreadable = BridgeError::Folder {
        message: UNREADABLE,
    };
    match fs::read(dir.join(RECORDS)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| unreadable),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(unreadable),
    }
}

/// Only call while holding the exclusive lock.
fn save(dir: &Path, records: &[Record]) -> Result<()> {
    let data = serde_json::to_vec_pretty(records).map_err(|_| STORAGE)?;
    let temp = dir.join(".incognito.tmp");
    File::create(&temp)
        .and_then(|mut file| {
            file.write_all(&data)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, dir.join(RECORDS)))
        .map_err(|_| STORAGE)
}

fn lock_file(dir: &Path) -> Result<File> {
    fs::create_dir_all(dir)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join(LOCK))
        })
        .map_err(|_| STORAGE)
}

/// Waits for the gate. File locks also hold across windows and app instances.
async fn lock(dir: &Path, exclusive: bool) -> Result<File> {
    let file = lock_file(dir)?;
    tokio::task::spawn_blocking(move || {
        if exclusive {
            file.lock()
        } else {
            file.lock_shared()
        }
        .map(|()| file)
    })
    .await
    .map_err(|_| STORAGE)?
    .map_err(|_| STORAGE)
}

fn try_lock(dir: &Path) -> Result<Option<File>> {
    let file = lock_file(dir)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(_)) => Err(STORAGE),
    }
}

/// A release, or a change to the records, holds the gate exclusively right now.
fn exclusively_held(dir: &Path) -> Result<bool> {
    match lock_file(dir)?.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(_)) => Err(STORAGE),
    }
}

/// Permission to talk to Overleaf, holding the gate until dropped. Acquire it before the
/// sync mutex, and never acquire a second one while holding it.
pub(crate) struct Exchange {
    _lock: Option<File>,
    /// Records directory and project root, only for an authorised release.
    release: Option<(PathBuf, PathBuf)>,
}

impl Exchange {
    fn held(lock: File) -> Self {
        Self {
            _lock: Some(lock),
            release: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self {
            _lock: None,
            release: None,
        }
    }

    /// Exchanging one project. Refused while it is paused.
    pub(crate) async fn project(dir: &Path, root: &Path) -> Result<Self> {
        let lock = lock(dir, false).await?;
        let id = linked_id(root).ok();
        if find(&load(dir)?, root, id.as_deref()).is_some() {
            return Err(BridgeError::Incognito);
        }
        Ok(Self::held(lock))
    }

    /// Downloading a project into a new folder.
    pub(crate) async fn checkout(dir: &Path, root: &Path, project_id: &str) -> Result<Self> {
        let lock = lock(dir, false).await?;
        if find(&load(dir)?, root, Some(project_id)).is_some() {
            return Err(BridgeError::Incognito);
        }
        Ok(Self::held(lock))
    }

    /// Account commands. An overdue release may still sign in.
    pub(crate) async fn account(dir: &Path, open_root: Option<&Path>, now: u64) -> Result<Self> {
        let lock = lock(dir, false).await?;
        let records = load(dir)?;
        if let Some(root) = open_root {
            let id = linked_id(root).ok();
            if find(&records, root, id.as_deref()).is_some()
                && !authorised(&records, root, id.as_deref(), now)
            {
                return Err(BridgeError::Incognito);
            }
        }
        Ok(Self::held(lock))
    }

    /// Reading Overleaf to prepare a release that is due.
    pub(crate) async fn due(dir: &Path, root: &Path, now: u64) -> Result<Self> {
        let lock = lock(dir, false).await?;
        let id = linked_id(root).ok();
        if !authorised(&load(dir)?, root, id.as_deref(), now) {
            return Err(BridgeError::Incognito);
        }
        Ok(Self::held(lock))
    }

    /// The one authorised release. Nothing else can run until it is dropped.
    pub(crate) async fn release(dir: &Path, root: &Path, now: u64) -> Result<Self> {
        let lock = lock(dir, true).await?;
        let id = linked_id(root).ok();
        let mut records = load(dir)?;
        let before = records.clone();
        reconcile(&mut records, root, id.as_deref(), true);
        if records != before {
            save(dir, &records)?;
        }
        if !authorised(&records, root, id.as_deref(), now) {
            return Err(BridgeError::Incognito);
        }
        Ok(Self {
            _lock: Some(lock),
            release: Some((dir.to_owned(), root.to_owned())),
        })
    }

    fn update(&self, state: Option<ReleaseState>) -> Result<()> {
        let Some((dir, root)) = &self.release else {
            return Err(STORAGE);
        };
        let mut records = load(dir)?;
        // `release` checked there is exactly one match, and nobody else can write meanwhile.
        let index = records
            .iter()
            .position(|r| &r.root == root)
            .ok_or(STORAGE)?;
        match state {
            Some(state) => records[index].release.as_mut().ok_or(STORAGE)?.state = state,
            None => {
                records.remove(index);
            }
        }
        save(dir, &records)
    }

    /// Uses up the authorisation. Call immediately before the first write.
    pub(crate) fn spend(&self) -> Result<()> {
        self.update(Some(ReleaseState::Running))
    }

    /// The release was verified: the project is no longer paused.
    pub(crate) fn complete(&self) -> Result<()> {
        self.update(None)
    }

    /// Keeps the project paused until the user decides.
    pub(crate) fn block(&self, reason: &str) -> Result<()> {
        self.update(Some(ReleaseState::Blocked {
            reason: reason.into(),
        }))
    }
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    since: u64,
    release_at: Option<u64>,
    state: &'static str,
    reason: Option<String>,
    /// The pause was set from another folder of the same Overleaf project.
    elsewhere: bool,
}

/// Saves what `reconcile` finds, when the gate is free.
fn settle(dir: &Path, root: &Path, releasing: bool) -> Result<(Vec<Record>, bool)> {
    let id = linked_id(root).ok();
    if exclusively_held(dir)? {
        return Ok((load(dir)?, false));
    }
    let records = load(dir)?;
    let mut next = records.clone();
    reconcile(&mut next, root, id.as_deref(), releasing);
    if next == records {
        return Ok((records, false));
    }
    let Some(_lock) = try_lock(dir)? else {
        return Ok((next, false));
    };
    let mut next = load(dir)?;
    reconcile(&mut next, root, id.as_deref(), releasing);
    save(dir, &next)?;
    Ok((next, true))
}

pub(crate) fn status(dir: &Path, root: &Path, now: u64) -> Result<Option<Status>> {
    let records = match settle(dir, root, false) {
        Ok((records, _)) => records,
        // Show the pause rather than let the UI assume there is none.
        Err(BridgeError::Folder {
            message: UNREADABLE,
        }) => {
            return Ok(Some(Status {
                since: 0,
                release_at: None,
                state: "blocked",
                reason: Some(UNREADABLE.into()),
                elsewhere: false,
            }))
        }
        Err(error) => return Err(error),
    };
    let id = linked_id(root).ok();
    Ok(find(&records, root, id.as_deref()).map(|record| {
        let (state, reason) = match &record.release {
            None => ("private", None),
            Some(release) => match &release.state {
                ReleaseState::Scheduled if now >= release.at => ("overdue", None),
                ReleaseState::Scheduled => ("scheduled", None),
                ReleaseState::Running => ("running", None),
                ReleaseState::Blocked { reason } => ("blocked", Some(reason.clone())),
            },
        };
        Status {
            since: record.since,
            release_at: record.release.as_ref().map(|r| r.at),
            state,
            reason,
            elsewhere: record.root != root,
        }
    }))
}

/// Pauses the open folder, or changes its schedule, on the user's explicit request.
async fn bind(
    dir: &Path,
    root: &Path,
    release_at: Option<u64>,
    now: u64,
    must_exist: bool,
) -> Result<()> {
    let id = linked_id(root)?;
    if find(&load(dir)?, root, Some(&id)).is_some() && exclusively_held(dir)? {
        return Err(BUSY);
    }
    // Waits for every running exchange before claiming to be private.
    let _lock = lock(dir, true).await?;
    let mut records = load(dir)?;
    let since = records
        .iter()
        .filter(|r| r.matches(root, Some(&id)))
        .map(|r| r.since)
        .min();
    if must_exist && since.is_none() {
        return Err(BridgeError::Folder {
            message: "Incognito editing is already off.",
        });
    }
    records.retain(|r| !r.matches(root, Some(&id)));
    records.push(Record {
        root: root.to_owned(),
        project_id: id,
        since: since.unwrap_or(now),
        release: release_at.map(|at| Release {
            at,
            state: ReleaseState::Scheduled,
        }),
    });
    save(dir, &records)
}

/// Turns incognito editing on, reschedules it, or cancels the timer.
pub(crate) async fn set(dir: &Path, root: &Path, release_at: Option<u64>, now: u64) -> Result<()> {
    if release_at.is_some_and(|at| at < now.saturating_add(60_000)) {
        return Err(BridgeError::Folder {
            message: "Choose a time at least a minute from now.",
        });
    }
    bind(dir, root, release_at, now, false).await
}

/// Makes the release due at once. The caller still has to run it.
pub(crate) async fn make_due(dir: &Path, root: &Path, now: u64) -> Result<()> {
    bind(dir, root, Some(now), now, true).await
}

/// Ends the pause. Sends nothing.
pub(crate) async fn end(dir: &Path, root: &Path) -> Result<()> {
    let id = linked_id(root).ok();
    if find(&load(dir)?, root, id.as_deref()).is_none() {
        return Ok(());
    }
    if exclusively_held(dir)? {
        return Err(BUSY);
    }
    let _lock = lock(dir, true).await?;
    let mut records = load(dir)?;
    records.retain(|r| !r.matches(root, id.as_deref()));
    save(dir, &records)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Tick {
    Idle,
    Changed,
    Due,
}

/// One look at the wall clock for the open project. `last` remembers the previous attempt.
pub(crate) fn tick(
    dir: &Path,
    root: &Path,
    now: u64,
    last: &mut Option<(PathBuf, u64)>,
) -> Result<Tick> {
    let id = linked_id(root).ok();
    let records = load(dir)?;
    let Some(record) = find(&records, root, id.as_deref()) else {
        return Ok(Tick::Idle);
    };
    let due = matches!(&record.release, Some(Release { at, state: ReleaseState::Scheduled }) if now >= *at);
    let interrupted = matches!(&record.release, Some(r) if r.state == ReleaseState::Running);
    let moved = record.root != root && !record.root.exists();
    if !due && !interrupted && !moved {
        return Ok(Tick::Idle);
    }
    let (records, changed) = settle(dir, root, due)?;
    let waited = !matches!(last, Some((tried, at))
        if tried == root && now < at.saturating_add(RETRY_AFTER_MS));
    if waited && authorised(&records, root, id.as_deref(), now) {
        *last = Some((root.to_owned(), now));
        return Ok(Tick::Due);
    }
    Ok(if changed { Tick::Changed } else { Tick::Idle })
}

pub(crate) fn records_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_local_data_dir().map_err(|_| STORAGE)
}

/// Watches for a due release. It compares the wall clock, so sleeping the Mac is harmless.
pub(crate) fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let Some(root) = app.state::<AppState>().open_root() else {
                continue;
            };
            let Ok(dir) = records_dir(&app) else {
                continue;
            };
            match tick(&dir, &root, crate::backups::now(), &mut last) {
                Ok(Tick::Due) => {
                    let _ = app.emit(CHANGED_EVENT, ());
                    let _ = app.emit(DUE_EVENT, ());
                }
                Ok(Tick::Changed) => {
                    let _ = app.emit(CHANGED_EVENT, ());
                }
                Ok(Tick::Idle) | Err(_) => (),
            }
        }
    });
}

fn open_root(state: &AppState) -> Result<PathBuf> {
    state.open_root().ok_or(BridgeError::NoProject)
}

#[tauri::command]
pub(crate) async fn incognito_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Status>> {
    status(
        &records_dir(&app)?,
        &open_root(&state)?,
        crate::backups::now(),
    )
}

#[tauri::command]
pub(crate) async fn set_incognito(
    app: AppHandle,
    state: State<'_, AppState>,
    release_at: Option<u64>,
) -> Result<()> {
    set(
        &records_dir(&app)?,
        &open_root(&state)?,
        release_at,
        crate::backups::now(),
    )
    .await?;
    super::sync::forget_comparison().await;
    let _ = app.emit(CHANGED_EVENT, ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn release_now(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    make_due(
        &records_dir(&app)?,
        &open_root(&state)?,
        crate::backups::now(),
    )
    .await?;
    let _ = app.emit(CHANGED_EVENT, ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn end_incognito(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    end(&records_dir(&app)?, &open_root(&state)?).await?;
    let _ = app.emit(CHANGED_EVENT, ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testing::Paper;
    use super::*;

    const NOW: u64 = 1_000_000_000;
    const AT: u64 = NOW + 3_600_000;

    fn state_of(dir: &Path, root: &Path, now: u64) -> &'static str {
        status(dir, root, now).unwrap().unwrap().state
    }

    #[tokio::test]
    async fn nothing_is_allowed_until_the_deadline() {
        let paper = Paper::new("deadline", "deadline");
        let (dir, root) = (&paper.data, &paper.root);
        assert_eq!(status(dir, root, NOW).unwrap(), None);
        assert!(set(dir, root, Some(NOW + 59_999), NOW).await.is_err());
        set(dir, root, Some(AT), NOW).await.unwrap();
        assert_eq!(state_of(dir, root, NOW), "scheduled");

        let early = AT - 60_000;
        let mut last = None;
        assert_eq!(tick(dir, root, early, &mut last).unwrap(), Tick::Idle);
        assert!(Exchange::project(dir, root).await.is_err());
        assert!(Exchange::account(dir, Some(root), early).await.is_err());
        assert!(Exchange::due(dir, root, early).await.is_err());
        assert!(Exchange::release(dir, root, early).await.is_err());
        assert!(Exchange::account(dir, None, early).await.is_ok());

        assert_eq!(state_of(dir, root, AT), "overdue");
        assert_eq!(tick(dir, root, AT, &mut last).unwrap(), Tick::Due);
        assert_eq!(tick(dir, root, AT + 59_999, &mut last).unwrap(), Tick::Idle);
        assert_eq!(tick(dir, root, AT + 60_000, &mut last).unwrap(), Tick::Due);
        assert!(Exchange::account(dir, Some(root), AT).await.is_ok());
        assert!(Exchange::due(dir, root, AT).await.is_ok());
        assert!(Exchange::project(dir, root).await.is_err());

        // Cancelling the timer keeps the project private.
        set(dir, root, None, AT).await.unwrap();
        assert_eq!(state_of(dir, root, AT), "private");
        assert!(Exchange::due(dir, root, AT).await.is_err());
        assert!(make_due(dir, root, AT).await.is_ok());
        assert_eq!(state_of(dir, root, AT), "overdue");

        end(dir, root).await.unwrap();
        assert_eq!(status(dir, root, AT).unwrap(), None);
        assert!(Exchange::project(dir, root).await.is_ok());
        assert!(make_due(dir, root, AT).await.is_err());
        assert!(paper.log().is_empty());
        paper.remove();
    }

    #[tokio::test]
    async fn moving_copying_or_relinking_keeps_the_pause() {
        let paper = Paper::new("moving", "moving");
        let dir = &paper.data;
        set(dir, &paper.root, Some(AT), NOW).await.unwrap();

        // Another folder of the same project is paused too, and leaves the schedule alone.
        let copy = paper.folder("copy", "moving");
        assert!(Exchange::project(dir, &copy).await.is_err());
        let seen = status(dir, &copy, NOW).unwrap().unwrap();
        assert!(seen.elsewhere);
        assert_eq!(seen.state, "scheduled");
        assert_eq!(state_of(dir, &paper.root, NOW), "scheduled");

        // Relinking the folder never lifts the pause.
        paper.link("other");
        assert!(Exchange::project(dir, &paper.root).await.is_err());
        let seen = status(dir, &paper.root, NOW).unwrap().unwrap();
        assert_eq!(seen.state, "blocked");
        assert_eq!(seen.reason.as_deref(), Some(RELINKED));
        paper.link("moving");

        set(dir, &paper.root, Some(AT), NOW).await.unwrap();
        let moved = paper.root.with_file_name("moved");
        fs::rename(&paper.root, &moved).unwrap();
        assert!(Exchange::project(dir, &moved).await.is_err());
        let mut last = None;
        assert_eq!(tick(dir, &moved, NOW, &mut last).unwrap(), Tick::Changed);
        assert_eq!(state_of(dir, &moved, AT), "blocked");
        assert_eq!(tick(dir, &moved, AT, &mut last).unwrap(), Tick::Idle);
        assert!(Exchange::release(dir, &moved, AT).await.is_err());
        assert!(paper.log().is_empty());
        paper.remove();
    }

    #[tokio::test]
    async fn a_copy_open_at_the_deadline_stops_the_release() {
        let paper = Paper::new("copied", "copied");
        let dir = &paper.data;
        set(dir, &paper.root, Some(AT), NOW).await.unwrap();
        let copy = paper.folder("copy", "copied");
        let mut last = None;
        assert_eq!(tick(dir, &copy, AT, &mut last).unwrap(), Tick::Changed);
        assert_eq!(state_of(dir, &copy, AT), "blocked");
        assert!(Exchange::release(dir, &paper.root, AT).await.is_err());
        paper.remove();
    }

    #[tokio::test]
    async fn enabling_waits_for_a_running_exchange() {
        let paper = Paper::new("waiting", "waiting");
        let (dir, root) = (paper.data.clone(), paper.root.clone());
        let running = Exchange::project(&dir, &root).await.unwrap();
        let enabling = tokio::spawn({
            let (dir, root) = (dir.clone(), root.clone());
            async move { set(&dir, &root, None, NOW).await }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!enabling.is_finished());
        assert_eq!(status(&dir, &root, NOW).unwrap(), None);
        drop(running);
        enabling.await.unwrap().unwrap();
        assert!(Exchange::project(&dir, &root).await.is_err());
        paper.remove();
    }

    #[tokio::test]
    async fn an_unreadable_file_pauses_everything() {
        let paper = Paper::new("corrupt", "corrupt");
        let (dir, root) = (&paper.data, &paper.root);
        fs::write(dir.join(RECORDS), "{").unwrap();
        assert!(Exchange::project(dir, root).await.is_err());
        assert!(Exchange::checkout(dir, root, "any").await.is_err());
        assert!(Exchange::account(dir, None, NOW).await.is_err());
        assert!(Exchange::due(dir, root, AT).await.is_err());
        assert!(Exchange::release(dir, root, AT).await.is_err());
        assert!(set(dir, root, None, NOW).await.is_err());
        assert!(end(dir, root).await.is_err());
        assert!(tick(dir, root, AT, &mut None).is_err());
        assert_eq!(state_of(dir, root, NOW), "blocked");
        assert_eq!(fs::read(dir.join(RECORDS)).unwrap(), b"{");
        paper.remove();
    }
}
