//! Runs the author's own signed-in Claude Code, locked down to text in and text out.
//!
//! The process gets a cleared environment (no API keys or other providers), an empty working
//! directory and no tools, except that a research conversation gets exactly the four read-only
//! tools of `tools.rs`, answered over the same pipes. Before any text is written to it, it must
//! show a subscription, extra usage turned off, quota left and nothing extra loaded; before a
//! later message of a conversation, a new process must. Whenever that is unclear, nothing is sent. Errors are fixed text: nothing the process printed, and no
//! manuscript text, reaches them.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::{sleep, sleep_until, timeout, Instant};

use super::process::{
    self, cancelled, kill_group, timestamp, uuid, Error, Pipe, Progress, Reply, Scratch, Window,
    CONTROL_TIMEOUT, INTERRUPT_GRACE, MAX_REPLY,
};
use super::providers::{Choice, Effort, Model, Setup};
use super::tools::{self, Tools};

/// Older versions lack the options that lock the process down.
const MINIMUM: (u32, u32, u32) = (2, 1, 358);
/// What a status check starts with. It sends no text.
const STATUS_MODEL: &str = "sonnet";
/// Built-in and MCP tools the process may offer without a tool set: none.
const TOOLS: [&str; 0] = [];
/// Claude Code may list the tools a moment after it connects to them.
const TOOL_CHECKS: usize = 50;

/// The command with nothing inherited but what signing in needs: no keys, tokens or providers.
pub(super) fn command(setup: &Setup, binary: &Path) -> Command {
    let mut command = process::command(setup, binary);
    command
        // Without this and the empty directory, `@path` in the text reads that file.
        .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    command
}

fn version_number(output: &str) -> Option<(u32, u32, u32)> {
    let (version, name) = output.trim().split_once(' ')?;
    if name != "(Claude Code)" {
        return None;
    }
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

async fn version(setup: &Setup, binary: &Path) -> Option<(u32, u32, u32)> {
    let output = process::output(command(setup, binary).arg("--version"), 1024).await?;
    version_number(&output)
}

/// The first install that is new enough; there may be several.
pub(super) async fn find(setup: &Setup) -> Result<(PathBuf, String), Error> {
    for binary in &setup.claude {
        if !binary.is_file() {
            continue;
        }
        if let Some(found) = version(setup, binary).await.filter(|v| *v >= MINIMUM) {
            let (major, minor, patch) = found;
            return Ok((binary.clone(), format!("{major}.{minor}.{patch}")));
        }
    }
    Err(Error::Unavailable)
}

/// Removes what Claude Code may have kept for this session id, and nothing else.
fn forget_session(home: &Path, session: &str) {
    let Ok(projects) = std::fs::read_dir(home.join(".claude/projects")) else {
        return;
    };
    for project in projects.flatten() {
        if !project.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for name in [session.to_owned(), format!("{session}.jsonl")] {
            let path = project.path().join(name);
            match path.symlink_metadata() {
                Ok(found) if found.is_dir() => drop(std::fs::remove_dir_all(path)),
                Ok(_) => drop(std::fs::remove_file(path)),
                Err(_) => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// One locked-down session
// ---------------------------------------------------------------------------

/// What the handshake showed, also for the settings page.
#[derive(Debug, Default)]
pub(crate) struct Status {
    pub(crate) found: bool,
    pub(crate) version: Option<String>,
    pub(crate) signed_in: bool,
    pub(crate) plan: Option<String>,
    pub(crate) five_hour: Option<Window>,
    pub(crate) seven_day: Option<Window>,
    pub(crate) models: Vec<Model>,
    pub(crate) problem: Option<String>,
}

pub(crate) struct Session {
    pipe: Pipe,
    id: String,
    home: PathBuf,
    requests: u32,
    /// Whether this process was given the research tools.
    tooled: bool,
}

impl Session {
    fn spawn(
        setup: &Setup,
        binary: &Path,
        choice: Option<&Choice>,
        instructions: &str,
        tooled: bool,
    ) -> io::Result<Self> {
        let dir = Scratch::new()?;
        let id = uuid()?;
        let mut command = command(setup, binary);
        command
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--model",
                choice.map_or(STATUS_MODEL, |choice| &choice.model),
            ])
            .args(
                choice
                    .and_then(|choice| choice.effort)
                    .map(|effort| ["--effort", effort.as_str()])
                    .into_iter()
                    .flatten(),
            )
            .args([
                "--session-id",
                &id,
                "--no-session-persistence",
                "--tools",
                "",
                "--restricted",
                "--setting-sources",
                "",
                "--strict-mcp-config",
                "--mcp-config",
                if tooled {
                    tools::CONFIG
                } else {
                    r#"{"mcpServers":{}}"#
                },
                "--disable-slash-commands",
                "--no-chrome",
                "--permission-mode",
                "dontAsk",
                "--permission-prompts",
                "none",
                "--system-prompt",
                instructions,
            ]);
        if tooled {
            command.args(["--allowedTools", &tools::ALLOWED.join(",")]);
        }
        Ok(Self {
            pipe: Pipe::spawn(&mut command, dir)?,
            id,
            home: setup.home.clone(),
            requests: 0,
            tooled,
        })
    }

    /// Ends the process group and removes what it left.
    pub(crate) async fn stop(mut self) {
        self.pipe.stop().await;
    }

    /// Answers a request from Claude Code. Only messages for the one tool server, in a process
    /// that was given it, are accepted.
    async fn serve(&mut self, message: &Value, tools: &mut dyn Tools) -> Result<(), Error> {
        let request = &message["request"];
        if !self.tooled
            || request["subtype"] != "mcp_message"
            || request["server_name"] != tools::SERVER
        {
            return Err(Error::Tools);
        }
        let id = message["request_id"].as_str().ok_or(Error::Failed)?;
        let reply = tools::answer(&request["message"], tools).await?;
        self.pipe
            .write(&json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": id,
                    "response": { "mcp_response": reply },
                },
            }))
            .await
    }

    /// Writes a control request and returns its id.
    async fn request(&mut self, request: Value) -> Result<String, Error> {
        self.requests += 1;
        let id = self.requests.to_string();
        let message = json!({ "type": "control_request", "request_id": id, "request": request });
        self.pipe.write(&message).await?;
        Ok(id)
    }

    async fn control(&mut self, request: Value, tools: &mut dyn Tools) -> Result<Value, Error> {
        let exchange = async {
            let id = self.request(request).await?;
            loop {
                let mut message = self.pipe.read().await?;
                match message["type"].as_str() {
                    Some("control_response") => {
                        let response = &mut message["response"];
                        if response["request_id"] != id.as_str() || response["subtype"] != "success"
                        {
                            return Err(Error::Failed);
                        }
                        return Ok(response["response"].take());
                    }
                    // Nothing may ask Underleaf for anything but its own tools.
                    Some("control_request") if self.tooled => {
                        self.serve(&message, tools).await?;
                    }
                    Some("control_request") => return Err(Error::Failed),
                    _ => {}
                }
            }
        };
        timeout(CONTROL_TIMEOUT, exchange)
            .await
            .map_err(|_| Error::Failed)?
    }

    /// Checks the account, the limits and what is loaded. No text has been sent yet.
    async fn handshake(
        &mut self,
        choice: Option<&Choice>,
        status: &mut Status,
        tools: &mut dyn Tools,
    ) -> Result<(), Error> {
        let initialized = self
            .control(json!({ "subtype": "initialize", "hooks": null }), tools)
            .await?;
        // The reply names the account; only the plan and the models are kept.
        let plan = plan(&initialized["account"])?;
        status.signed_in = true;
        status.plan = Some(plan);
        status.models = models(&initialized);
        if let Some(choice) = choice {
            choice.offered(&status.models)?;
        }
        let usage = self
            .control(json!({ "subtype": "get_usage" }), tools)
            .await?;
        check_usage(&usage, status)?;
        if self.tooled {
            return self.check_tools(tools).await;
        }
        let context = self.context(tools).await?;
        let found = context["mcpTools"].as_array().ok_or(Error::Failed)?;
        if !same_names(found.iter().map(|t| t["name"].as_str()), &TOOLS) {
            return Err(Error::Tools);
        }
        Ok(())
    }

    /// What is loaded into the conversation. No instruction files may be.
    async fn context(&mut self, tools: &mut dyn Tools) -> Result<Value, Error> {
        let context = self
            .control(json!({ "subtype": "get_context_usage" }), tools)
            .await?;
        let no_memory = context["memoryFiles"].as_array().is_some_and(Vec::is_empty);
        no_memory.then_some(context).ok_or(Error::Failed)
    }

    /// Exactly the four research tools, from exactly one server, which is Underleaf itself.
    async fn check_tools(&mut self, tools: &mut dyn Tools) -> Result<(), Error> {
        for attempt in 1.. {
            let context = self.context(tools).await?;
            let found = context["mcpTools"].as_array().ok_or(Error::Failed)?;
            let expected = found.iter().all(|tool| {
                tool["serverName"] == tools::SERVER
                    && tool["name"]
                        .as_str()
                        .is_some_and(|name| tools::ALLOWED.contains(&name))
            });
            if !expected {
                return Err(Error::Tools);
            }
            if found.len() == tools::ALLOWED.len()
                && same_names(found.iter().map(|t| t["name"].as_str()), &tools::ALLOWED)
            {
                break;
            }
            // Not all listed yet.
            if attempt == TOOL_CHECKS {
                return Err(Error::Tools);
            }
            sleep(Duration::from_millis(100)).await;
        }
        let status = self
            .control(json!({ "subtype": "mcp_status" }), tools)
            .await?;
        let servers = status["mcpServers"].as_array().ok_or(Error::Tools)?;
        let [server] = servers.as_slice() else {
            return Err(Error::Tools);
        };
        let listed = server["tools"].as_array().ok_or(Error::Tools)?;
        (only_server(server)
            && listed.len() == tools::NAMES.len()
            && same_names(listed.iter().map(|t| t["name"].as_str()), &tools::NAMES))
        .then_some(())
        .ok_or(Error::Tools)
    }

    /// Sends one message and collects the reply. Stop the session after any error.
    ///
    /// Setting `interrupt` asks Claude Code to end the turn. If it does in time the session can
    /// still be used.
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
        self.pipe
            .write(&json!({
                "type": "user",
                "message": { "role": "user", "content": content },
                "parent_tool_use_id": null,
                "session_id": "",
            }))
            .await?;
        let mut model = None;
        let mut text = String::new();
        let mut length = 0;
        let mut rejected = None;
        // Once interrupted: when to give up, the request to be answered and the reply so far.
        let mut deadline = None;
        let mut request = None;
        let mut acknowledged = false;
        let mut finished = None;
        loop {
            if acknowledged {
                if let Some(reply) = finished.take() {
                    return Ok(reply);
                }
            }
            let message = tokio::select! {
                biased;
                () = cancelled(interrupt), if deadline.is_none() => {
                    deadline = Some(Instant::now() + INTERRUPT_GRACE);
                    request = Some(self.request(json!({ "subtype": "interrupt" })).await?);
                    continue;
                }
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    return Err(Error::Failed);
                }
                message = self.pipe.read() => message?,
            };
            match message["type"].as_str() {
                Some("system") if message["subtype"] == "init" => {
                    check_init(&message, self.tooled)?;
                    let name = message["model"].as_str().unwrap_or_default().to_owned();
                    progress(Progress::Model(&name));
                    model = Some(name);
                }
                Some("stream_event") => {
                    if model.is_none() {
                        return Err(Error::Failed);
                    }
                    let event = &message["event"];
                    check_block(&event["content_block"], self.tooled)?;
                    // With tools, one reply can come in several pieces of text.
                    let starts = self.tooled
                        && event["type"] == "content_block_start"
                        && event["content_block"]["type"] == "text"
                        && !text.is_empty();
                    let delta = if starts {
                        Some("\n\n")
                    } else if event["type"] == "content_block_delta"
                        && event["delta"]["type"] == "text_delta"
                    {
                        Some(event["delta"]["text"].as_str().ok_or(Error::Failed)?)
                    } else {
                        None
                    };
                    if let Some(delta) = delta {
                        length += delta.chars().count();
                        if length > MAX_REPLY {
                            return Err(Error::Failed);
                        }
                        text.push_str(delta);
                        progress(Progress::Text(delta));
                    }
                }
                Some("assistant") => {
                    for block in message["message"]["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        check_block(block, self.tooled)?;
                    }
                }
                Some("control_request") if self.tooled => {
                    if deadline.is_some() {
                        self.serve(&message, &mut tools::Stopped).await?;
                    } else {
                        self.serve(&message, tools).await?;
                    }
                }
                Some("control_request") => return Err(Error::Tools),
                Some("control_response") => {
                    acknowledged |= request.is_some()
                        && message["response"]["request_id"].as_str() == request.as_deref();
                }
                Some("rate_limit_event") => {
                    let info = &message["rate_limit_info"];
                    if !matches!(info["isUsingOverage"], Value::Null | Value::Bool(false)) {
                        return Err(Error::ExtraUsage);
                    }
                    if info["status"] == "rejected" {
                        rejected = Some(info["resetsAt"].as_i64());
                    }
                }
                Some("result") => {
                    let interrupted = deadline.is_some();
                    let completed =
                        message["is_error"] == false && message["terminal_reason"] == "completed";
                    if !interrupted && (!completed || model.is_none()) {
                        return Err(rejected.map_or(Error::Failed, Error::Quota));
                    }
                    let usage = &message["usage"];
                    let count = |name: &str| usage[name].as_u64().unwrap_or(0);
                    let reply = Reply {
                        text: std::mem::take(&mut text),
                        input_tokens: count("input_tokens")
                            + count("cache_creation_input_tokens")
                            + count("cache_read_input_tokens"),
                        output_tokens: count("output_tokens"),
                        model: model.clone().unwrap_or_default(),
                        interrupted,
                    };
                    if !interrupted {
                        return Ok(reply);
                    }
                    finished = Some(reply);
                }
                _ => {}
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The group first, so nothing writes again after the clean-up.
        kill_group(self.pipe.group.id);
        forget_session(&self.home, &self.id);
    }
}

/// The subscription plan. Anything that could be billed another way is refused.
fn plan(account: &Value) -> Result<String, Error> {
    let account = account.as_object().ok_or(Error::Failed)?;
    if account.contains_key("apiKeySource") {
        return Err(Error::ApiBilling);
    }
    match account.get("apiProvider").and_then(Value::as_str) {
        Some("firstParty") => {}
        Some(_) => return Err(Error::ApiBilling),
        None => return Err(Error::Failed),
    }
    match account.get("subscriptionType").and_then(Value::as_str) {
        Some(plan) if !plan.is_empty() => Ok(plan.to_owned()),
        _ => match account.get("tokenSource").and_then(Value::as_str) {
            None | Some("none") => Err(Error::SignedOut),
            Some(_) => Err(Error::ApiBilling),
        },
    }
}

/// The models it offers by name. `default` is left out: it changes with the plan.
fn models(initialized: &Value) -> Vec<Model> {
    initialized["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let id = model["value"].as_str().filter(|id| *id != "default")?;
            let efforts = match model["supportsEffort"] == true {
                true => Effort::offered(
                    model["supportedEffortLevels"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                ),
                false => Vec::new(),
            };
            Some(Model::new(
                id,
                model["displayName"].as_str().unwrap_or(id),
                efforts,
            ))
        })
        .collect()
}

fn check_usage(usage: &Value, status: &mut Status) -> Result<(), Error> {
    if usage["rate_limits_available"] != true {
        return Err(Error::Failed);
    }
    let limits = &usage["rate_limits"];
    let window = |name: &str| {
        let window = &limits[name];
        Some(Window {
            used: window["utilization"].as_f64()?,
            resets_at: window["resets_at"].as_str().and_then(timestamp),
        })
    };
    status.five_hour = window("five_hour");
    status.seven_day = window("seven_day");
    let extra = &limits["extra_usage"];
    match extra["is_enabled"].as_bool() {
        Some(false) => {}
        Some(true) => return Err(Error::ExtraUsage),
        None => return Err(Error::Failed),
    }
    // Not always reported, but either could mean that something can be paid for.
    if !matches!(extra["credits_can_pay"].as_str(), None | Some("no"))
        || !matches!(limits["spend"]["enabled"], Value::Null | Value::Bool(false))
    {
        return Err(Error::ExtraUsage);
    }
    let (Some(five_hour), Some(seven_day)) = (&status.five_hour, &status.seven_day) else {
        return Err(Error::Failed);
    };
    process::full([five_hour, seven_day].into_iter())
}

fn same_names<'a>(found: impl Iterator<Item = Option<&'a str>>, expected: &[&str]) -> bool {
    let found: Option<BTreeSet<&str>> = found.collect();
    found.is_some_and(|found| found == expected.iter().copied().collect())
}

/// The one tool server a research conversation may have: Underleaf, over the same pipes.
fn only_server(server: &Value) -> bool {
    server["name"] == tools::SERVER && server["source"] == "sdk" && server["status"] == "connected"
}

/// What a turn starts with. Agents and built-in plugins are unusable without tools.
fn check_init(init: &Value, tooled: bool) -> Result<(), Error> {
    let list = |name: &str| init[name].as_array().ok_or(Error::Tools);
    let strings = |name: &str| Ok::<_, Error>(list(name)?.iter().map(Value::as_str));
    let expected: &[&str] = if tooled { &tools::ALLOWED } else { &TOOLS };
    let servers = list("mcp_servers")?;
    let servers = if tooled {
        servers.len() == 1 && only_server(&servers[0])
    } else {
        servers.is_empty()
    };
    let allowed = same_names(strings("tools")?, expected)
        && list("tools")?.len() == expected.len()
        && servers
        && list("skills")?.is_empty()
        && list("slash_commands")?.is_empty()
        && list("plugins")?.iter().all(|plugin| {
            plugin["source"]
                .as_str()
                .is_some_and(|source| source.ends_with("@builtin"))
        })
        && init["apiKeySource"] == "none"
        && init["permissionMode"] == "dontAsk";
    allowed.then_some(()).ok_or(Error::Tools)
}

/// Any kind of tool call is unexpected, except one of the research tools.
fn check_block(block: &Value, tooled: bool) -> Result<(), Error> {
    match block["type"].as_str() {
        Some("tool_use")
            if tooled
                && block["name"]
                    .as_str()
                    .is_some_and(|name| tools::ALLOWED.contains(&name)) =>
        {
            Ok(())
        }
        Some(kind) if kind.contains("tool_use") => Err(Error::Tools),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// Finds Claude Code, starts it and runs the handshake. Sends no text. With `tools` the process
/// is given the research tools. A `choice` it does not report is refused.
pub(crate) async fn start(
    setup: &Setup,
    choice: Option<&Choice>,
    instructions: &str,
    status: &mut Status,
    tools: Option<&mut dyn Tools>,
    cancel: &mut watch::Receiver<bool>,
) -> Result<Session, Error> {
    if let Some(choice) = choice {
        choice.safe()?;
    }
    let (binary, version) = tokio::select! {
        found = find(setup) => found?,
        () = cancelled(cancel) => return Err(Error::Stopped),
    };
    status.found = true;
    status.version = Some(version);
    if *cancel.borrow() {
        return Err(Error::Stopped);
    }
    let tooled = tools.is_some();
    let mut none = tools::NoTools;
    let tools = match tools {
        Some(tools) => tools,
        None => &mut none,
    };
    let mut session =
        Session::spawn(setup, &binary, choice, instructions, tooled).map_err(|_| Error::Failed)?;
    let checked = tokio::select! {
        checked = session.handshake(choice, status, tools) => checked,
        () = cancelled(cancel) => Err(Error::Stopped),
    };
    match checked {
        Ok(()) => Ok(session),
        Err(error) => {
            session.stop().await;
            Err(error)
        }
    }
}

/// One request and its reply, from a new process that is gone when this returns.
pub(crate) async fn ask(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    input: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply, Error> {
    let mut status = Status::default();
    let mut session = start(
        setup,
        Some(choice),
        instructions,
        &mut status,
        None,
        &mut cancel,
    )
    .await?;
    // There is nothing to keep, so stopping kills the process rather than interrupting it.
    let (_keep, mut interrupt) = watch::channel(false);
    let mut none = tools::NoTools;
    let mut quiet = |_: Progress| {};
    let reply = tokio::select! {
        // A request cancelled during the handshake is never sent.
        biased;
        () = cancelled(&mut cancel) => Err(Error::Stopped),
        reply = timeout(
            setup.turn_timeout,
            session.turn(input, &mut none, &mut quiet, &mut interrupt),
        ) => {
            reply.unwrap_or(Err(Error::Failed))
        }
    };
    session.stop().await;
    reply
}

/// The handshake alone, in a new process that has no tools, is sent no text and is gone when this
/// returns. Also how a later message of a conversation is cleared: a process that has had a turn
/// no longer says whether extra usage is on.
pub(crate) async fn check(
    setup: &Setup,
    choice: Option<&Choice>,
    status: &mut Status,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    let session = start(setup, choice, "Status check.", status, None, cancel).await?;
    session.stop().await;
    Ok(())
}

/// Whether a request could be sent now, and why not.
pub(crate) async fn status(setup: &Setup) -> Status {
    let mut status = Status::default();
    let (_keep, mut cancel) = watch::channel(false);
    if let Err(error) = check(setup, None, &mut status, &mut cancel).await {
        status.problem = Some(error.message(super::providers::Provider::Claude));
    }
    status
}

#[cfg(all(test, unix))]
pub(super) mod tests;
