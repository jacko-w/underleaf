//! Everything that talks to an AI: Claude Code, Codex or Antigravity, whichever the author chose.
//! A command builds the exact text to send, the author sees what it is, and only `grammar_send`,
//! `ai_send` or `chat_send` passes it on. Nothing here starts on its own.

mod agent;
mod antigravity;
pub(crate) mod chat;
mod codex;
mod grammar;
mod netcdf;
mod process;
mod prose;
pub(crate) mod providers;
pub(crate) mod results;
mod sandbox;
pub(crate) mod scope;
mod tools;
mod verify;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::watch;

use crate::visibility::{self, Use, Visible};
use crate::{err, AppState, CmdResult};
use providers::{Choice, Setup};

const STALE: &str = "Build the preview again.";

enum Kind {
    Grammar(grammar::Batch),
    Verify(Box<verify::Check>),
}

/// Exactly what one click on Send would pass to the chosen tool.
struct Prepared {
    id: String,
    root: PathBuf,
    kind: Kind,
    choice: Choice,
    instructions: &'static str,
    input: String,
}

#[derive(Default)]
struct Desk {
    /// Bumped whenever what may be sent changes, so nothing built before then is kept.
    epoch: u64,
    pending: Option<Prepared>,
    /// Stops the request in progress. There is at most one.
    running: Option<watch::Sender<bool>>,
    /// What the last Verify paper report allows to be applied.
    checked: Option<Arc<verify::Checked>>,
}

impl Desk {
    const fn new() -> Self {
        Self {
            epoch: 0,
            pending: None,
            running: None,
            checked: None,
        }
    }

    fn store(&mut self, epoch: u64, prepared: Prepared) -> bool {
        let current = epoch == self.epoch;
        if current {
            self.pending = Some(prepared);
        }
        current
    }

    /// Hands out a prepared request once, and only for the project it was built from and the
    /// choice it showed. A different choice discards it.
    fn take(
        &mut self,
        id: &str,
        choice: &Choice,
        root: Option<&Path>,
    ) -> Result<(Prepared, watch::Receiver<bool>), &'static str> {
        if self.running.is_some() {
            return Err("A request is already running.");
        }
        self.pending.take_if(|p| p.id == id && p.choice != *choice);
        let prepared = self
            .pending
            .take_if(|p| p.id == id && root == Some(p.root.as_path()))
            .ok_or(STALE)?;
        let (stop, stopped) = watch::channel(false);
        self.running = Some(stop);
        Ok((prepared, stopped))
    }

    fn cancel(&self) {
        if let Some(stop) = &self.running {
            let _ = stop.send(true);
        }
    }

    fn clear(&mut self) {
        self.epoch += 1;
        self.pending = None;
        self.checked = None;
        self.cancel();
    }
}

/// Verify paper.
static DESK: Mutex<Desk> = Mutex::new(Desk::new());
/// The grammar check. It runs while the author writes on, so nothing else may stop or block it.
static GRAMMAR: Mutex<Desk> = Mutex::new(Desk::new());

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|e| e.into_inner())
}

/// Forgets what Verify paper prepared and reported, and stops its request.
pub(crate) fn forget() {
    lock(&DESK).clear();
}

/// The project has changed: forget what was prepared, stop and close the conversation.
pub(crate) fn clear() {
    lock(&DESK).clear();
    lock(&GRAMMAR).clear();
    chat::clear();
}

/// What AI may read is now `ids`, or could not be saved.
pub(crate) fn selection_changed(ids: Option<&[String]>) {
    lock(&DESK).clear();
    chat::selection_changed(ids);
}

/// What the grammar check may read has changed.
pub(crate) fn grammar_selection_changed() {
    lock(&GRAMMAR).clear();
}

/// The app is quitting: leave no process behind.
pub(crate) fn shutdown() {
    clear();
    process::kill_all();
}

/// Marks the request as finished, however it ended.
struct Running<'a>(&'a Mutex<Desk>);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        lock(self.0).running = None;
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    id: String,
    choice: Choice,
    instructions: &'static str,
    input: String,
    estimated_tokens: usize,
    withheld: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Answer {
    /// Of a grammar check.
    suggestions: Vec<grammar::Suggestion>,
    /// Of Verify paper.
    report: Option<verify::Report>,
    discarded: usize,
    input_tokens: u64,
    output_tokens: u64,
    model: String,
}

async fn send(
    desk: &Mutex<Desk>,
    setup: &Setup,
    root: Option<PathBuf>,
    id: &str,
    choice: &Choice,
) -> CmdResult<Answer> {
    let (prepared, stop, epoch) = {
        let mut desk = lock(desk);
        let (prepared, stop) = desk.take(id, choice, root.as_deref())?;
        (prepared, stop, desk.epoch)
    };
    let _running = Running(desk);
    let reply = providers::ask(
        setup,
        &prepared.choice,
        prepared.instructions,
        &prepared.input,
        stop,
    )
    .await
    .map_err(|error| error.message(prepared.choice.provider))?;
    let (suggestions, report, discarded) = match prepared.kind {
        Kind::Grammar(batch) => {
            let (suggestions, discarded) = batch.review(&reply.text)?;
            (suggestions, None, discarded)
        }
        Kind::Verify(check) => {
            let (report, checked) = check.review(&reply.text).await?;
            let mut desk = lock(desk);
            // Judging reads files, and what may be read can change meanwhile.
            if desk.epoch != epoch {
                return Err(STALE.into());
            }
            if let Some(checked) = checked {
                desk.checked = Some(Arc::new(checked));
            }
            let discarded = report.discarded;
            (Vec::new(), Some(report), discarded)
        }
    };
    Ok(Answer {
        suggestions,
        report,
        discarded,
        input_tokens: reply.input_tokens,
        output_tokens: reply.output_tokens,
        model: reply.model,
    })
}

#[tauri::command]
pub(crate) async fn ai_send(
    state: State<'_, AppState>,
    id: String,
    choice: Choice,
) -> CmdResult<Answer> {
    send(&DESK, &Setup::from_env(), state.open_root(), &id, &choice).await
}

#[tauri::command]
pub(crate) fn ai_cancel() {
    lock(&DESK).cancel();
}

#[tauri::command]
pub(crate) async fn grammar_send(
    state: State<'_, AppState>,
    id: String,
    choice: Choice,
) -> CmdResult<Answer> {
    let setup = Setup::from_env();
    send(&GRAMMAR, &setup, state.open_root(), &id, &choice).await
}

#[tauri::command]
pub(crate) fn grammar_cancel() {
    lock(&GRAMMAR).cancel();
}

fn prepare(
    desk: &Mutex<Desk>,
    epoch: u64,
    root: PathBuf,
    visible: &Visible,
    choice: Choice,
) -> CmdResult<Preview> {
    let (batch, input) = grammar::prepare(visible)?;
    let request = (grammar::INSTRUCTIONS, input, visible.withheld());
    keep(desk, epoch, root, Kind::Grammar(batch), choice, request)
}

/// Keeps a request until Send and returns what it would send.
fn keep(
    desk: &Mutex<Desk>,
    epoch: u64,
    root: PathBuf,
    kind: Kind,
    choice: Choice,
    (instructions, input, withheld): (&'static str, String, usize),
) -> CmdResult<Preview> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let preview = Preview {
        id: id.clone(),
        choice: choice.clone(),
        instructions,
        input: input.clone(),
        estimated_tokens: (instructions.chars().count() + input.chars().count()) / 4,
        withheld,
    };
    let prepared = Prepared {
        id,
        root,
        kind,
        choice,
        instructions,
        input,
    };
    if !lock(desk).store(epoch, prepared) {
        return Err(STALE.into());
    }
    Ok(preview)
}

#[tauri::command]
pub(crate) async fn grammar_prepare(
    app: AppHandle,
    state: State<'_, AppState>,
    sections: Vec<String>,
    choice: Choice,
) -> CmdResult<Preview> {
    let epoch = lock(&GRAMMAR).epoch;
    let (dir, project, main) = visibility::context(&app, &state)?;
    let visible = Visible::load(&dir, &project, &main, Use::Grammar, Some(&sections))
        .await
        .map_err(err)?;
    let root = project.root().to_path_buf();
    prepare(&GRAMMAR, epoch, root, &visible, choice)
}

#[tauri::command]
pub(crate) async fn verify_prepare(
    app: AppHandle,
    state: State<'_, AppState>,
    sections: Vec<String>,
    attachments: Vec<chat::Attachment>,
    choice: Choice,
    apply: bool,
) -> CmdResult<Preview> {
    let epoch = lock(&DESK).epoch;
    let context = chat::context(&app, &state)?;
    let ncks = netcdf::Ncks::from_env();
    let check = verify::request(&context, &sections, &attachments, ncks, apply).await?;
    let request = (
        verify::INSTRUCTIONS,
        check.input().to_owned(),
        check.withheld(),
    );
    let root = context.project.root().to_path_buf();
    keep(
        &DESK,
        epoch,
        root,
        Kind::Verify(Box::new(check)),
        choice,
        request,
    )
}

/// The changes for the numbers the author ticked. The editor makes them.
#[tauri::command]
pub(crate) async fn verify_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> CmdResult<Vec<verify::Edit>> {
    let checked = lock(&DESK).checked.clone();
    let checked = checked
        .filter(|c| state.open_root().as_ref() == Some(&c.root))
        .ok_or("Run the check again.")?;
    checked.edits(&ids, &results::sources(&app, &state)?).await
}

#[cfg(all(test, unix))]
mod tests;
