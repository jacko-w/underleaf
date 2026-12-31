//! Runs the author's own Codex as `codex app-server`, JSON lines over pipes.
//!
//! Whatever may receive text runs inside the sandbox, with a home of its own that holds nothing
//! but a link to the sign-in, which it may read and not replace. Before any text is written to it,
//! it must show a ChatGPT subscription that cannot spend credits, quota left, the chosen model,
//! and a thread with no tools but those Underleaf answers itself and no instruction files.
//! Signing in, signing out and renewing the sign-in run Codex as the author does, and never
//! start a thread.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tokio::sync::watch;
use tokio::time::{sleep_until, timeout, Instant};

use super::process::{
    self, cancelled, Error, Pipe, Progress, Reply, Scratch, Window, CONTROL_TIMEOUT,
    INTERRUPT_GRACE, MAX_REPLY,
};
use super::providers::{self, Choice, Effort, Found, Info, Limit, Model, Provider, Setup};
use super::sandbox;
use super::tools::{self, Tools};

/// Older versions lack the options that keep a thread to Underleaf's tools.
const MINIMUM: (u32, u32, u32) = (0, 179, 0);
/// A sign-in file older than this is renewed before it is used.
const RENEW_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Where the contained Codex is told to renew its sign-in: nowhere. It could not save the new
/// one, and the old one would stop working everywhere.
const NOWHERE: &str = "http://127.0.0.1:9/";
const DEVELOPER: &str = "Use no tool but those this conversation lists. Do only what the \
    instructions ask.";
const MAX_MODEL_PAGES: usize = 10;

fn version_number(output: &str) -> Option<(u32, u32, u32)> {
    providers::version_number(output.strip_prefix("codex-cli ")?)
}

async fn find(setup: &Setup) -> Result<(PathBuf, String), Error> {
    providers::find_native(setup, &setup.codex, MINIMUM, version_number).await
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

struct Rpc {
    pipe: Pipe,
    sent: u64,
}

impl Rpc {
    async fn send(&mut self, method: &str, params: Option<Value>) -> Result<u64, Error> {
        self.sent += 1;
        let mut message = json!({ "id": self.sent, "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        self.pipe.write(&message).await?;
        Ok(self.sent)
    }

    /// A request and its result. Codex may ask nothing of Underleaf meanwhile.
    async fn call(&mut self, method: &str, params: Option<Value>) -> Result<Value, Error> {
        let exchange = async {
            let id = self.send(method, params).await?;
            loop {
                let mut message = self.pipe.read().await?;
                if message.get("method").is_some() {
                    match message.get("id") {
                        Some(_) => return Err(Error::Tools),
                        None => continue,
                    }
                }
                // An answer to a request that was given up on.
                if message["id"].as_u64() != Some(id) {
                    continue;
                }
                return match message.get("error") {
                    Some(_) => Err(Error::Failed),
                    None => Ok(message["result"].take()),
                };
            }
        };
        timeout(CONTROL_TIMEOUT, exchange)
            .await
            .map_err(|_| Error::Failed)?
    }

    async fn initialize(&mut self) -> Result<(), Error> {
        self.call(
            "initialize",
            Some(json!({
                "clientInfo": {
                    "name": "underleaf",
                    "title": "Underleaf",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": true, "requestAttestation": false },
            })),
        )
        .await?;
        self.pipe.write(&json!({ "method": "initialized" })).await
    }
}

/// Codex as the author runs it. It is never given text and never starts a thread.
async fn plain(setup: &Setup, binary: &Path) -> Result<Rpc, Error> {
    let dir = Scratch::new().map_err(|_| Error::Failed)?;
    let mut command = process::command(setup, binary);
    command.arg("app-server");
    let pipe = Pipe::spawn(&mut command, dir).map_err(|_| Error::Failed)?;
    let mut rpc = Rpc { pipe, sent: 0 };
    rpc.initialize().await?;
    Ok(rpc)
}

/// Codex inside the sandbox, with a home that holds only a link to the sign-in.
fn contained(setup: &Setup, binary: &Path, auth: &Path) -> Result<Rpc, Error> {
    let failed = |_| Error::Failed;
    let dir = Scratch::new().map_err(failed)?;
    let home = dir.folder("home").map_err(failed)?;
    let temporary = dir.folder("tmp").map_err(failed)?;
    dir.folder("work").map_err(failed)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(auth, home.join("auth.json")).map_err(failed)?;
    let mut command = sandbox::command(setup, binary, dir.path(), &[("AUTH", auth)])?;
    command
        .arg("app-server")
        .env("HOME", &home)
        .env("CODEX_HOME", &home)
        .env("TMPDIR", temporary)
        .env("SSL_CERT_FILE", "/etc/ssl/cert.pem")
        .env("CODEX_REFRESH_TOKEN_URL_OVERRIDE", NOWHERE);
    let pipe = Pipe::spawn(&mut command, dir).map_err(failed)?;
    Ok(Rpc { pipe, sent: 0 })
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

/// The sign-in file, links resolved. It is never opened.
fn sign_in_file(setup: &Setup) -> Result<PathBuf, Error> {
    setup
        .home
        .join(".codex/auth.json")
        .canonicalize()
        .map_err(|_| Error::SignedOut)
}

fn stale(auth: &Path) -> bool {
    std::fs::metadata(auth)
        .and_then(|found| found.modified())
        .is_ok_and(|at| {
            SystemTime::now()
                .duration_since(at)
                .is_ok_and(|age| age > RENEW_AFTER)
        })
}

/// Has Codex renew its sign-in as it does for the author. Whether it worked shows next.
async fn renew(setup: &Setup, binary: &Path) {
    let Ok(mut rpc) = plain(setup, binary).await else {
        return;
    };
    let _ = rpc
        .call("account/read", Some(json!({ "refreshToken": true })))
        .await;
    rpc.pipe.stop().await;
}

/// The subscription plan. Anything that could be billed by use is refused.
fn plan(reply: &Value) -> Result<String, Error> {
    let account = reply.get("account").ok_or(Error::Failed)?;
    if account.is_null() {
        return Err(Error::SignedOut);
    }
    match account["type"].as_str() {
        Some("chatgpt") => {}
        Some(_) => return Err(Error::ApiBilling),
        None => return Err(Error::Failed),
    }
    let plan = account["planType"].as_str().ok_or(Error::Plan)?;
    let by_use = ["usage_based", "automation"]
        .iter()
        .any(|kind| plan.contains(kind));
    if plan.is_empty() || plan == "unknown" || plan == "hc_consumption" || by_use {
        return Err(Error::Plan);
    }
    Ok(plan.to_owned())
}

/// No bucket may have credits, spend control or a full window.
fn limits(reply: &Value, found: &mut Found) -> Result<(), Error> {
    let main = &reply["rateLimits"];
    if !main["primary"].is_object() {
        return Err(Error::Failed);
    }
    let buckets = match &reply["rateLimitsByLimitId"] {
        Value::Object(buckets) => buckets.values().collect(),
        Value::Null => Vec::new(),
        _ => return Err(Error::Failed),
    };
    let mut windows = Vec::new();
    for (index, bucket) in std::iter::once(main).chain(buckets).enumerate() {
        let credits = &bucket["credits"];
        let balance = &credits["balance"];
        if credits["hasCredits"] != false
            || credits["unlimited"] != false
            || !(balance.is_null() || balance == "0")
        {
            return Err(Error::Credits);
        }
        for window in [&bucket["primary"], &bucket["secondary"]] {
            if window.is_null() {
                continue;
            }
            let read = Window {
                used: window["usedPercent"].as_f64().ok_or(Error::Failed)?,
                resets_at: window["resetsAt"].as_i64(),
            };
            if index == 0 {
                let label = match window["windowDurationMins"].as_u64() {
                    Some(300) => "5-hour limit",
                    Some(10_080) => "Weekly limit",
                    _ => "Limit",
                };
                found.limits.push(Limit {
                    label: label.into(),
                    window: read.clone(),
                });
            }
            windows.push(read);
        }
        if !matches!(
            bucket["spendControlReached"],
            Value::Null | Value::Bool(false)
        ) {
            return Err(Error::Quota(None));
        }
    }
    process::full(windows.iter())?;
    if !main["rateLimitReachedType"].is_null() {
        return Err(Error::Quota(None));
    }
    if reply["ordinaryUsageAllowed"] != true {
        return Err(Error::Credits);
    }
    Ok(())
}

async fn account(rpc: &mut Rpc, reply: Value, found: &mut Found) -> Result<(), Error> {
    let plan = plan(&reply)?;
    found.signed_in = true;
    found.plan = Some(plan);
    let reply = rpc.call("account/rateLimits/read", None).await?;
    limits(&reply, found)
}

async fn models(rpc: &mut Rpc) -> Result<Vec<Model>, Error> {
    let mut models = Vec::new();
    let mut params = json!({});
    for _ in 0..MAX_MODEL_PAGES {
        let reply = rpc.call("model/list", Some(params)).await?;
        for model in reply["data"].as_array().ok_or(Error::Failed)? {
            if model["hidden"] != false {
                continue;
            }
            let Some(id) = model["model"].as_str() else {
                continue;
            };
            let efforts = Effort::offered(
                model["supportedReasoningEfforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e["reasoningEffort"].as_str()),
            );
            models.push(Model::new(
                id,
                model["displayName"].as_str().unwrap_or(id),
                efforts,
            ));
        }
        match reply["nextCursor"].as_str() {
            Some(cursor) => params = json!({ "cursor": cursor }),
            None => return Ok(models),
        }
    }
    Err(Error::Failed)
}

/// A contained process that has shown the account, the limits and the models. No text is sent
/// and no thread started. The sign-in is renewed first if it is old or cannot be read.
async fn connect(setup: &Setup, binary: &Path, found: &mut Found) -> Result<Rpc, Error> {
    sandbox::require(setup)?;
    let auth = sign_in_file(setup)?;
    let mut renewed = stale(&auth);
    if renewed {
        renew(setup, binary).await;
    }
    let (mut rpc, reply) = loop {
        let mut rpc = contained(setup, binary, &auth)?;
        let read = match rpc.initialize().await {
            Ok(()) => rpc.call("account/read", Some(json!({}))).await,
            Err(error) => Err(error),
        };
        match read {
            Ok(reply) => break (rpc, reply),
            Err(error) => {
                rpc.pipe.stop().await;
                if renewed {
                    return Err(error);
                }
                renewed = true;
                renew(setup, binary).await;
            }
        }
    };
    let checked = match account(&mut rpc, reply, found).await {
        // The models are still worth showing when a limit is reached.
        checked @ (Ok(()) | Err(Error::Quota(_))) => match models(&mut rpc).await {
            Ok(models) => {
                found.models = models;
                checked
            }
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    match checked {
        Ok(()) => Ok(rpc),
        Err(error) => {
            rpc.pipe.stop().await;
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// A thread
// ---------------------------------------------------------------------------

pub(crate) struct Session {
    rpc: Rpc,
    thread: String,
    model: String,
    effort: Option<Effort>,
    /// Whether this thread was given the research tools.
    tooled: bool,
    /// Input and output tokens of the thread so far.
    used: (u64, u64),
}

fn dynamic_tools() -> Value {
    tools::definitions()
        .as_array()
        .into_iter()
        .flatten()
        .map(|tool| {
            json!({
                "type": "function",
                "name": tool["name"],
                "description": tool["description"],
                "inputSchema": tool["inputSchema"],
            })
        })
        .collect()
}

/// The thread's id, if it is as locked down as it was asked to be.
fn check_thread(reply: &Value, model: &str) -> Result<String, Error> {
    if reply["isolatedDynamicTools"] != true {
        return Err(Error::Tools);
    }
    if reply["model"] != model {
        return Err(Error::Rerouted);
    }
    let bare = reply["instructionSources"]
        .as_array()
        .is_some_and(Vec::is_empty);
    if !bare
        || reply["thread"]["ephemeral"] != true
        || reply["modelProvider"] != "openai"
        || reply["approvalPolicy"] != "never"
        || reply["sandbox"]["type"] != "readOnly"
    {
        return Err(Error::Failed);
    }
    reply["thread"]["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Error::Failed)
}

async fn open(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    tooled: bool,
) -> Result<Session, Error> {
    let (binary, _) = find(setup).await?;
    let mut found = Found::default();
    let mut rpc = connect(setup, &binary, &mut found).await?;
    let thread = async {
        choice.offered(&found.models)?;
        // A limit that was reached has already refused; see `connect`.
        let work = rpc.pipe.group.dir().join("work");
        let reply = rpc
            .call(
                "thread/start",
                Some(json!({
                    "model": choice.model,
                    "ephemeral": true,
                    "cwd": work,
                    "approvalPolicy": "never",
                    "sandbox": "read-only",
                    "allowProviderModelFallback": false,
                    "isolatedDynamicTools": true,
                    "environments": [],
                    "baseInstructions": instructions,
                    "developerInstructions": DEVELOPER,
                    "dynamicTools": if tooled { dynamic_tools() } else { json!([]) },
                })),
            )
            .await?;
        check_thread(&reply, &choice.model)
    }
    .await;
    match thread {
        Ok(thread) => Ok(Session {
            rpc,
            thread,
            model: choice.model.clone(),
            effort: choice.effort,
            tooled,
            used: (0, 0),
        }),
        Err(error) => {
            rpc.pipe.stop().await;
            Err(error)
        }
    }
}

/// Finds Codex, runs every check and starts a thread. Sends no text.
pub(crate) async fn start(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    tooled: bool,
    cancel: &mut watch::Receiver<bool>,
) -> Result<Session, Error> {
    if *cancel.borrow() {
        return Err(Error::Stopped);
    }
    tokio::select! {
        biased;
        () = cancelled(cancel) => Err(Error::Stopped),
        session = open(setup, choice, instructions, tooled) => session,
    }
}

impl Session {
    pub(crate) async fn stop(mut self) {
        self.rpc.pipe.stop().await;
    }

    /// The account and limits as they are now, before another message.
    pub(crate) async fn recheck(&mut self) -> Result<(), Error> {
        let reply = self.rpc.call("account/read", Some(json!({}))).await?;
        account(&mut self.rpc, reply, &mut Found::default()).await
    }

    /// Answers a call to one of the research tools.
    async fn serve(&mut self, message: &Value, tools: &mut dyn Tools) -> Result<(), Error> {
        let params = &message["params"];
        let name = params["tool"].as_str().unwrap_or_default();
        if !self.tooled
            || message["method"] != "item/tool/call"
            || params["threadId"] != self.thread.as_str()
            || !params["namespace"].is_null()
            || !tools::NAMES.contains(&name)
        {
            return Err(Error::Tools);
        }
        let output = tools.call(name, &params["arguments"]).await?;
        self.rpc
            .pipe
            .write(&json!({
                "id": message["id"],
                "result": {
                    "success": !output.is_error,
                    "contentItems": [{ "type": "inputText", "text": output.text }],
                },
            }))
            .await
    }

    /// Nothing but messages, reasoning and, with tools, calls to them may happen in a thread.
    fn check_item(&self, item: &Value) -> Result<(), Error> {
        match item["type"].as_str() {
            Some("userMessage" | "reasoning" | "agentMessage") => Ok(()),
            Some("dynamicToolCall")
                if self.tooled
                    && item["namespace"].is_null()
                    && item["tool"]
                        .as_str()
                        .is_some_and(|name| tools::NAMES.contains(&name)) =>
            {
                Ok(())
            }
            _ => Err(Error::Tools),
        }
    }

    /// Sends one message and collects the reply. Stop the session after any error.
    ///
    /// Setting `interrupt` asks Codex to end the turn. If it does in time the thread can still
    /// be used.
    pub(crate) async fn turn(
        &mut self,
        content: &str,
        tools: &mut dyn Tools,
        progress: &mut (dyn FnMut(Progress) + Send),
        interrupt: &mut watch::Receiver<bool>,
    ) -> Result<Reply, Error> {
        if *interrupt.borrow() {
            return Err(Error::Stopped);
        }
        let mut params = json!({
            "threadId": self.thread,
            "input": [{ "type": "text", "text": content, "text_elements": [] }],
        });
        if let Some(effort) = self.effort {
            params["effort"] = effort.as_str().into();
        }
        let started = self.rpc.send("turn/start", Some(params)).await?;
        progress(Progress::Model(&self.model));
        let mut turn: Option<String> = None;
        let mut text = String::new();
        let mut length = 0;
        let mut item = String::new();
        let mut total = self.used;
        let mut quota = false;
        // Once interrupted: when to give up and whether Codex has been told.
        let mut deadline = None;
        let mut told = false;
        loop {
            if deadline.is_some() && !told {
                if let Some(turn) = &turn {
                    let params = json!({ "threadId": self.thread, "turnId": turn });
                    self.rpc.send("turn/interrupt", Some(params)).await?;
                    told = true;
                }
            }
            let message = tokio::select! {
                biased;
                () = cancelled(interrupt), if deadline.is_none() => {
                    deadline = Some(Instant::now() + INTERRUPT_GRACE);
                    continue;
                }
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    return Err(Error::Failed);
                }
                message = self.rpc.pipe.read() => message?,
            };
            let params = &message["params"];
            let Some(method) = message["method"].as_str() else {
                if message["id"].as_u64() == Some(started) {
                    let id = message["result"]["turn"]["id"].as_str();
                    turn = Some(id.ok_or(Error::Failed)?.to_owned());
                }
                continue;
            };
            if message.get("id").is_some() {
                if deadline.is_some() {
                    self.serve(&message, &mut tools::Stopped).await?;
                } else {
                    self.serve(&message, tools).await?;
                }
                continue;
            }
            // Another thread would be an agent of Codex's own.
            let ours = params["threadId"].is_null() || params["threadId"] == self.thread.as_str();
            match method {
                "item/started" | "item/completed" => {
                    if !ours {
                        return Err(Error::Tools);
                    }
                    self.check_item(&params["item"])?;
                }
                "item/agentMessage/delta" => {
                    if !ours {
                        return Err(Error::Tools);
                    }
                    let delta = params["delta"].as_str().ok_or(Error::Failed)?;
                    let id = params["itemId"].as_str().unwrap_or_default();
                    // With tools, one reply can come in several messages.
                    if id != item && !text.is_empty() {
                        text.push_str("\n\n");
                        progress(Progress::Text("\n\n"));
                    }
                    id.clone_into(&mut item);
                    length += delta.chars().count();
                    if length > MAX_REPLY {
                        return Err(Error::Failed);
                    }
                    text.push_str(delta);
                    progress(Progress::Text(delta));
                }
                "thread/tokenUsage/updated" => {
                    let usage = &params["tokenUsage"]["total"];
                    total = (
                        usage["inputTokens"].as_u64().unwrap_or(total.0),
                        usage["outputTokens"].as_u64().unwrap_or(total.1),
                    );
                }
                "account/rateLimits/updated" => {
                    let credits = &params["rateLimits"]["credits"];
                    if credits["hasCredits"] == true || credits["unlimited"] == true {
                        return Err(Error::Credits);
                    }
                }
                "model/rerouted" => return Err(Error::Rerouted),
                "thread/settings/updated" => {
                    let model = &params["threadSettings"]["model"];
                    if !model.is_null() && model != self.model.as_str() {
                        return Err(Error::Rerouted);
                    }
                }
                "error" => {
                    quota |= params["error"]["codexErrorInfo"] == "usageLimitExceeded";
                }
                "turn/completed" if ours => {
                    let ended = &params["turn"];
                    for found in ended["items"].as_array().into_iter().flatten() {
                        self.check_item(found)?;
                    }
                    let interrupted = deadline.is_some();
                    if !interrupted && ended["status"] != "completed" {
                        let limit = ended["error"]["codexErrorInfo"] == "usageLimitExceeded";
                        return Err(match quota || limit {
                            true => Error::Quota(None),
                            false => Error::Failed,
                        });
                    }
                    let reply = Reply {
                        text,
                        input_tokens: total.0.saturating_sub(self.used.0),
                        output_tokens: total.1.saturating_sub(self.used.1),
                        model: self.model.clone(),
                        interrupted,
                    };
                    self.used = total;
                    return Ok(reply);
                }
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// One request and its reply, from a new process that is gone when this returns.
pub(crate) async fn ask(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    input: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply, Error> {
    let mut session = start(setup, choice, instructions, false, &mut cancel).await?;
    let mut none = tools::NoTools;
    let mut quiet = |_: Progress| {};
    // Cancelling interrupts the turn, and the process is killed either way.
    let reply = timeout(
        setup.turn_timeout,
        session.turn(input, &mut none, &mut quiet, &mut cancel),
    )
    .await
    .unwrap_or(Err(Error::Failed));
    session.stop().await;
    match reply {
        _ if *cancel.borrow() => Err(Error::Stopped),
        reply => reply,
    }
}

/// Whether a request could be sent now, and why not. No thread is started.
pub(crate) async fn info(setup: &Setup) -> Info {
    let installed = setup.codex.iter().any(|p| p.is_file());
    let mut found = Found::default();
    let mut version = None;
    let checked = async {
        let (binary, reported) = find(setup).await?;
        version = Some(reported);
        connect(setup, &binary, &mut found).await
    }
    .await;
    let problem = match checked {
        Ok(mut rpc) => {
            rpc.pipe.stop().await;
            None
        }
        Err(error) => Some(error),
    };
    Info::new(Provider::Codex, installed, version, found, problem)
}

// ---------------------------------------------------------------------------
// Signing in and out
// ---------------------------------------------------------------------------

/// Codex opens nothing by itself here: it gives the address, and receives the browser's answer
/// itself.
async fn browser_sign_in(
    setup: &Setup,
    rpc: &mut Rpc,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    let started = rpc
        .call("account/login/start", Some(json!({ "type": "chatgpt" })))
        .await?;
    let login = started["loginId"].as_str().ok_or(Error::Failed)?;
    let url = started["authUrl"]
        .as_str()
        .filter(|url| {
            url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        })
        .ok_or(Error::Failed);
    let waited = async {
        let url = url?;
        let mut opener = process::command(setup, &setup.opener);
        process::output(opener.arg(url), 1024)
            .await
            .ok_or(Error::Failed)?;
        loop {
            let message = rpc.pipe.read().await?;
            let params = &message["params"];
            if message["method"] == "account/login/completed" && params["loginId"] == login {
                return (params["success"] == true)
                    .then_some(())
                    .ok_or(Error::Failed);
            }
        }
    };
    let ended = tokio::select! {
        biased;
        () = cancelled(cancel) => Err(Error::Stopped),
        ended = timeout(setup.login_timeout, waited) => ended.unwrap_or(Err(Error::Failed)),
    };
    if ended.is_err() {
        let _ = rpc
            .call("account/login/cancel", Some(json!({ "loginId": login })))
            .await;
    }
    ended
}

pub(crate) async fn sign_in(
    setup: &Setup,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    let (binary, _) = find(setup).await?;
    if *cancel.borrow() {
        return Err(Error::Stopped);
    }
    let mut rpc = plain(setup, &binary).await?;
    let ended = browser_sign_in(setup, &mut rpc, cancel).await;
    rpc.pipe.stop().await;
    ended
}

pub(crate) async fn sign_out(setup: &Setup) -> Result<(), Error> {
    let (binary, _) = find(setup).await?;
    let mut rpc = plain(setup, &binary).await?;
    let ended = rpc.call("account/logout", None).await;
    rpc.pipe.stop().await;
    ended.map(drop)
}

#[cfg(all(test, unix))]
pub(super) mod tests;
