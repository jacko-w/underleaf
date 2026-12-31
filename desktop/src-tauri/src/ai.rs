//! Everything that talks to Claude Code. A command builds the exact text to send, the author
//! reads it, and only `ai_send` or `chat_send` passes it on. Nothing here starts on its own.

mod agent;
pub(crate) mod chat;
mod grammar;
mod prose;
pub(crate) mod scope;
mod tools;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::watch;

use crate::visibility::{self, Use, Visible};
use crate::{err, AppState, CmdResult};
use agent::{Model, Setup, Status};

const STALE: &str = "Build the preview again.";

enum Kind {
    Grammar(grammar::Batch),
}

/// Exactly what one click on Send would pass to Claude Code.
struct Prepared {
    id: String,
    root: PathBuf,
    kind: Kind,
    model: Model,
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
}

impl Desk {
    fn store(&mut self, epoch: u64, prepared: Prepared) -> bool {
        let current = epoch == self.epoch;
        if current {
            self.pending = Some(prepared);
        }
        current
    }

    /// Hands out a prepared request once, and only for the project it was built from.
    fn take(
        &mut self,
        id: &str,
        root: Option<&Path>,
    ) -> Result<(Prepared, watch::Receiver<bool>), &'static str> {
        if self.running.is_some() {
            return Err("A request is already running.");
        }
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
        self.cancel();
    }
}

static DESK: Mutex<Desk> = Mutex::new(Desk {
    epoch: 0,
    pending: None,
    running: None,
});

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|e| e.into_inner())
}

/// The project has changed: forget what was prepared, stop and close the conversation.
pub(crate) fn clear() {
    lock(&DESK).clear();
    chat::clear();
}

/// What AI may read is now `ids`, or could not be saved.
pub(crate) fn selection_changed(ids: Option<&[String]>) {
    lock(&DESK).clear();
    chat::selection_changed(ids);
}

/// The app is quitting: leave no process behind.
pub(crate) fn shutdown() {
    clear();
    agent::kill_all();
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
    model: Model,
    instructions: &'static str,
    input: String,
    estimated_tokens: usize,
    withheld: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Answer {
    suggestions: Vec<grammar::Suggestion>,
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
) -> CmdResult<Answer> {
    let (prepared, stop) = lock(desk).take(id, root.as_deref())?;
    let _running = Running(desk);
    let reply = agent::ask(
        setup,
        prepared.model,
        prepared.instructions,
        &prepared.input,
        stop,
    )
    .await
    .map_err(err)?;
    let Kind::Grammar(batch) = prepared.kind;
    let (suggestions, discarded) = batch.review(&reply.text)?;
    Ok(Answer {
        suggestions,
        discarded,
        input_tokens: reply.input_tokens,
        output_tokens: reply.output_tokens,
        model: reply.model,
    })
}

/// Whether Claude Code can be used, and how much of the plan is left. Sends no prompt.
#[tauri::command]
pub(crate) async fn ai_status() -> Status {
    agent::status(&Setup::from_env()).await
}

#[tauri::command]
pub(crate) async fn ai_send(state: State<'_, AppState>, id: String) -> CmdResult<Answer> {
    send(&DESK, &Setup::from_env(), state.open_root(), &id).await
}

#[tauri::command]
pub(crate) fn ai_cancel() {
    lock(&DESK).cancel();
}

fn prepare(
    desk: &Mutex<Desk>,
    epoch: u64,
    root: PathBuf,
    visible: &Visible,
    model: Model,
) -> CmdResult<Preview> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let (batch, input) = grammar::prepare(visible)?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    let instructions = grammar::INSTRUCTIONS;
    let preview = Preview {
        id: id.clone(),
        model,
        instructions,
        input: input.clone(),
        estimated_tokens: (instructions.chars().count() + input.chars().count()) / 4,
        withheld: visible.withheld(),
    };
    let prepared = Prepared {
        id,
        root,
        kind: Kind::Grammar(batch),
        model,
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
    model: Model,
) -> CmdResult<Preview> {
    let epoch = lock(&DESK).epoch;
    let (dir, project, main) = visibility::context(&app, &state)?;
    let visible = Visible::load(&dir, &project, &main, Use::Ai, Some(&sections))
        .await
        .map_err(err)?;
    prepare(&DESK, epoch, project.root().to_path_buf(), &visible, model)
}

#[cfg(all(test, unix))]
mod tests;
