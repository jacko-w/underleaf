//! Runs the author's own Antigravity as `agy acp`, the Agent Client Protocol over pipes, for one
//! request at a time. It has no research conversation: its tools would need a server.
//!
//! Whatever may receive text runs inside the sandbox with settings that deny everything and an
//! agent that has no tools. Before any text is written to it, its quota command must show quota
//! left for the model's group, the sign-in must be a Google subscription, and its log must show
//! that the agent without tools was loaded: when it is not found, Antigravity quietly uses its
//! own. Any tool call or request from it stops the process.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::process::{
    self, cancelled, timestamp, Error, Pipe, Reply, Scratch, Window, CONTROL_TIMEOUT, MAX_REPLY,
};
use super::providers::{self, Choice, Effort, Found, Info, Limit, Model, Provider, Setup};
use super::sandbox;

/// Older versions lack the options used here.
const MINIMUM: (u32, u32, u32) = (1, 6, 6);
/// Sessions can take a while to open: the language server starts first.
const START_TIMEOUT: Duration = Duration::from_secs(60);
const SETTINGS: &str = r#"{"useG1Credits":false,"permissions":{"deny":["command(*)","read_file(*)","write_file(*)","read_url(*)","mcp(*)"]}}"#;
/// Makes it behave as over SSH, where it does not open a browser.
const NO_BROWSER: (&str, &str) = ("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0");
const WEEKLY: &str = "Weekly Limit Remaining";
const FIVE_HOURS: &str = "Five Hour Limit Remaining";

pub(super) async fn find(setup: &Setup) -> Result<(PathBuf, String), Error> {
    providers::find_native(
        setup,
        &setup.antigravity,
        MINIMUM,
        providers::version_number,
    )
    .await
}

/// Antigravity as the author runs it. It is never given text.
pub(super) fn plain(setup: &Setup, binary: &Path) -> Command {
    let mut command = process::command(setup, binary);
    command.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    command
}

// ---------------------------------------------------------------------------
// Quota
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Remaining {
    Percent(f64),
    /// This limit does not apply.
    Disabled,
    Unknown,
}

#[derive(Debug)]
struct Row {
    group: String,
    label: String,
    remaining: Remaining,
    resets_at: Option<i64>,
}

/// The tab-separated rows of `agy usage`.
fn rows(output: &str) -> Vec<Row> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::trim);
            let (group, label, remaining) = (fields.next()?, fields.next()?, fields.next()?);
            let remaining = match remaining.strip_suffix('%') {
                Some(number) => number
                    .parse()
                    .ok()
                    .filter(|n| (0.0..=100.0).contains(n))
                    .map_or(Remaining::Unknown, Remaining::Percent),
                None if remaining == "disabled" => Remaining::Disabled,
                None => Remaining::Unknown,
            };
            Some(Row {
                group: group.to_owned(),
                label: label.to_owned(),
                remaining,
                resets_at: fields.next().and_then(timestamp),
            })
        })
        .collect()
}

/// The quota a model draws on. Others are refused.
fn group(model: &str) -> Option<&'static str> {
    if model.starts_with("gemini-") {
        Some("Gemini Models")
    } else if model.starts_with("claude-") || model.starts_with("gpt-") {
        Some("Claude and GPT models")
    } else {
        None
    }
}

/// The weekly limit must have something left, and the five-hour one too unless it is off.
fn allowed(rows: &[Row], model: &str) -> Result<(), Error> {
    let group = group(model).ok_or(Error::Choice)?;
    for (label, may_be_off) in [(WEEKLY, false), (FIVE_HOURS, true)] {
        let row = rows
            .iter()
            .find(|row| row.group == group && row.label == label)
            .ok_or(Error::Failed)?;
        match row.remaining {
            Remaining::Percent(left) if left > 0.0 => {}
            Remaining::Percent(_) => return Err(Error::Quota(row.resets_at)),
            Remaining::Disabled if may_be_off => {}
            _ => return Err(Error::Failed),
        }
    }
    Ok(())
}

async fn usage(setup: &Setup, binary: &Path) -> Result<Vec<Row>, Error> {
    let mut command = plain(setup, binary);
    command.arg("usage").env(NO_BROWSER.0, NO_BROWSER.1);
    let output = process::output(&mut command, 16 * 1024)
        .await
        .ok_or(Error::Failed)?;
    Ok(rows(&output))
}

// ---------------------------------------------------------------------------
// One contained session
// ---------------------------------------------------------------------------

struct Acp {
    pipe: Pipe,
    sent: u64,
    session: String,
}

/// Writes the settings and the agent without tools, then starts inside the sandbox.
fn contained(setup: &Setup, binary: &Path, instructions: &str) -> Result<Acp, Error> {
    let failed = |_| Error::Failed;
    let dir = Scratch::new().map_err(failed)?;
    let gemini = dir.folder("gem").map_err(failed)?;
    let settings = dir.folder("gem/antigravity-cli").map_err(failed)?;
    let agent = dir.folder("gem/config/agents/underleaf").map_err(failed)?;
    let temporary = dir.folder("tmp").map_err(failed)?;
    dir.folder("work").map_err(failed)?;
    std::fs::write(settings.join("settings.json"), SETTINGS).map_err(failed)?;
    let definition = format!(
        "---\nname: underleaf\ndescription: Answers from the text it is given.\ntools: []\n\
         mainAgent: true\nsubagent: false\ninheritMcp: false\n---\n\n# Instructions\n\n\
         {instructions}\n"
    );
    std::fs::write(agent.join("agent.md"), definition).map_err(failed)?;

    let keychains = setup.home.join("Library/Keychains");
    let preferences = setup
        .home
        .join("Library/Preferences/com.apple.security.plist");
    let real = |path: PathBuf| path.canonicalize().unwrap_or(path);
    let mut command = sandbox::command(
        setup,
        binary,
        dir.path(),
        &[
            ("KEYCHAINS", &real(keychains)),
            ("SECPREF", &real(preferences)),
        ],
    )?;
    command
        .arg("acp")
        .arg("--gemini-dir")
        .arg(&gemini)
        .args([
            "--include-default-customizations=false",
            "--disable-telemetry",
            "--log-file",
        ])
        .arg(dir.path().join("a.log"))
        .args(["--agent", "underleaf"])
        .env("GEMINI_HOME", &gemini)
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .env(NO_BROWSER.0, NO_BROWSER.1)
        .env("TMPDIR", temporary);
    Ok(Acp {
        pipe: Pipe::spawn(&mut command, dir).map_err(failed)?,
        sent: 0,
        session: String::new(),
    })
}

/// What an update from the agent may be. A tool call, a plan or anything unknown is not.
fn check_update(update: &Value, model: &str) -> Result<(), Error> {
    match update["sessionUpdate"].as_str() {
        Some(
            "agent_message_chunk"
            | "agent_thought_chunk"
            | "user_message_chunk"
            | "usage_update"
            | "available_commands_update"
            | "session_info_update"
            | "current_mode_update",
        ) => Ok(()),
        Some("config_option_update") => {
            let chosen = current(update, "model");
            (chosen.is_none_or(|chosen| model.is_empty() || chosen == model))
                .then_some(())
                .ok_or(Error::Rerouted)
        }
        _ => Err(Error::Tools),
    }
}

/// The value one of the session's options has now.
fn current<'a>(reply: &'a Value, option: &str) -> Option<&'a str> {
    reply["configOptions"]
        .as_array()?
        .iter()
        .find(|found| found["id"] == option)?["currentValue"]
        .as_str()
}

impl Acp {
    async fn send(&mut self, method: &str, params: Value) -> Result<u64, Error> {
        self.sent += 1;
        self.pipe
            .write(&json!({
                "jsonrpc": "2.0", "id": self.sent, "method": method, "params": params,
            }))
            .await?;
        Ok(self.sent)
    }

    /// The next answer or update. The agent may ask nothing of Underleaf.
    async fn next(&mut self) -> Result<Value, Error> {
        let message = self.pipe.read().await?;
        if message.get("method").is_some() && message.get("id").is_some() {
            return Err(Error::Tools);
        }
        Ok(message)
    }

    /// A request and its whole answer, errors included.
    async fn exchange(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let exchange = async {
            let id = self.send(method, params).await?;
            loop {
                let message = self.next().await?;
                if message.get("method").is_none() {
                    if message["id"].as_u64() == Some(id) {
                        return Ok(message);
                    }
                } else if message["method"] == "session/update" {
                    check_update(&message["params"]["update"], "")?;
                }
            }
        };
        timeout(START_TIMEOUT, exchange)
            .await
            .map_err(|_| Error::Failed)?
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let mut answer = self.exchange(method, params).await?;
        match answer.get("error") {
            Some(_) => Err(Error::Failed),
            None => Ok(answer["result"].take()),
        }
    }

    /// Waits for the log to show that the agent without tools was loaded, and not the fallback.
    async fn check_agent(&self) -> Result<(), Error> {
        let log = self.pipe.group.dir().join("a.log");
        let deadline = tokio::time::Instant::now() + CONTROL_TIMEOUT / 4;
        loop {
            let written = std::fs::read(&log).unwrap_or_default();
            let written = String::from_utf8_lossy(&written);
            if written.contains("falling back to default") || written.contains("agentScript=false")
            {
                return Err(Error::Tools);
            }
            if written.contains("agentScript=true") {
                return Ok(());
            }
            if tokio::time::Instant::now() > deadline {
                return Err(Error::Tools);
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// The sign-in, the plan, the agent and the models. No text has been sent.
    async fn open(&mut self, found: &mut Found) -> Result<(), Error> {
        let initialized = self
            .call(
                "initialize",
                json!({ "protocolVersion": 1, "clientCapabilities": {} }),
            )
            .await?;
        if initialized["protocolVersion"] != 1 {
            return Err(Error::Unavailable);
        }
        let signed_in = self
            .exchange("authenticate", json!({ "methodId": "oauth-personal" }))
            .await?;
        if signed_in.get("error").is_some() {
            return Err(Error::SignedOut);
        }
        found.signed_in = true;
        let tier = &signed_in["result"]["_meta"]["antigravity"]["tier"];
        if !tier["id"].as_str().is_some_and(|id| id.starts_with("g1-")) {
            return Err(Error::Plan);
        }
        found.plan = tier["name"]
            .as_str()
            .map(|name| name.chars().take(40).collect());
        let work = self.pipe.group.dir().join("work");
        let session = self
            .call("session/new", json!({ "cwd": work, "mcpServers": [] }))
            .await?;
        self.check_agent().await?;
        self.session = session["sessionId"]
            .as_str()
            .ok_or(Error::Failed)?
            .to_owned();
        found.models = models(&session);
        Ok(())
    }

    /// Sets the chosen model and effort, and sees that they took.
    async fn choose(&mut self, choice: &Choice) -> Result<(), Error> {
        let mut options = vec![("model", choice.model.clone())];
        if let Some(effort) = choice.effort {
            options.push(("thought_level", effort.as_str().to_owned()));
        }
        for (option, value) in options {
            let reply = self
                .call(
                    "session/set_config_option",
                    json!({ "sessionId": self.session, "configId": option, "value": value }),
                )
                .await?;
            if current(&reply, option) != Some(value.as_str())
                || current(&reply, "model") != Some(choice.model.as_str())
            {
                return Err(Error::Rerouted);
            }
        }
        // Changing the model must not have changed the agent.
        self.check_agent().await
    }

    /// Sends the text and collects the reply.
    async fn prompt(&mut self, input: &str, model: &str) -> Result<Reply, Error> {
        let id = self
            .send(
                "session/prompt",
                json!({
                    "sessionId": self.session,
                    "prompt": [{ "type": "text", "text": input }],
                }),
            )
            .await?;
        let mut text = String::new();
        let mut length = 0;
        loop {
            let message = self.next().await?;
            if message.get("method").is_none() {
                if message["id"].as_u64() != Some(id) {
                    continue;
                }
                let result = &message["result"];
                if result["stopReason"] != "end_turn" {
                    return Err(Error::Failed);
                }
                let count = |name: &str| result["usage"][name].as_u64().unwrap_or(0);
                return Ok(Reply {
                    text,
                    input_tokens: count("inputTokens") + count("cachedReadTokens"),
                    output_tokens: count("outputTokens") + count("thoughtTokens"),
                    model: model.to_owned(),
                    interrupted: false,
                });
            }
            if message["method"] != "session/update" {
                continue;
            }
            let params = &message["params"];
            if params["sessionId"] != self.session.as_str() {
                return Err(Error::Tools);
            }
            let update = &params["update"];
            check_update(update, model)?;
            if update["sessionUpdate"] == "agent_message_chunk" {
                let chunk = update["content"]["text"].as_str().ok_or(Error::Failed)?;
                length += chunk.chars().count();
                if length > MAX_REPLY {
                    return Err(Error::Failed);
                }
                text.push_str(chunk);
            }
        }
    }
}

/// The session's models that come with effort levels. Its multi-agent ones have none.
fn models(session: &Value) -> Vec<Model> {
    let selectable: Vec<&str> = session["configOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|option| option["id"] == "model")
        .flat_map(|option| option["options"].as_array().into_iter().flatten())
        .filter_map(|option| option["value"].as_str())
        .collect();
    let mut models: Vec<Model> = Vec::new();
    for listed in session["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let split = listed["modelId"].as_str().and_then(|id| {
            let (model, effort) = id.rsplit_once('-')?;
            Some((model, Effort::parse(effort)?))
        });
        let Some((id, effort)) = split.filter(|(id, _)| selectable.contains(id)) else {
            continue;
        };
        match models.iter_mut().find(|model| model.id == id) {
            Some(model) => {
                model.efforts.push(effort);
                model.efforts.sort_unstable();
            }
            None => {
                let name = listed["name"].as_str().unwrap_or(id);
                let name = name.rsplit_once(" (").map_or(name, |(name, _)| name);
                models.push(Model::new(id, name, vec![effort]));
            }
        }
    }
    models
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

async fn request(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    input: &str,
) -> Result<Reply, Error> {
    let (binary, _) = find(setup).await?;
    sandbox::require(setup)?;
    allowed(&usage(setup, &binary).await?, &choice.model)?;
    let mut acp = contained(setup, &binary, instructions)?;
    let reply = async {
        let mut found = Found::default();
        acp.open(&mut found).await?;
        choice.offered(&found.models)?;
        acp.choose(choice).await?;
        timeout(setup.turn_timeout, acp.prompt(input, &choice.model))
            .await
            .unwrap_or(Err(Error::Failed))
    }
    .await;
    acp.pipe.stop().await;
    reply
}

/// One request and its reply, from a new process that is gone when this returns.
pub(crate) async fn ask(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    input: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply, Error> {
    if *cancel.borrow() {
        return Err(Error::Stopped);
    }
    // Dropping the request kills the process group.
    tokio::select! {
        biased;
        () = cancelled(&mut cancel) => Err(Error::Stopped),
        reply = request(setup, choice, instructions, input) => reply,
    }
}

/// The quota of each group, and whether each model can be used.
fn report(rows: &[Row], found: &mut Found) {
    for model in &mut found.models {
        model.problem = allowed(rows, &model.id)
            .err()
            .map(|error| error.message(Provider::Antigravity));
    }
    found.limits = rows
        .iter()
        .filter_map(|row| {
            let Remaining::Percent(left) = row.remaining else {
                return None;
            };
            let group = row.group.trim_end_matches(" Models");
            let group = group.trim_end_matches(" models");
            let label = match row.label.as_str() {
                WEEKLY => "weekly limit",
                FIVE_HOURS => "5-hour limit",
                _ => return None,
            };
            Some(Limit {
                label: format!("{group}: {label}"),
                window: Window {
                    used: 100.0 - left,
                    resets_at: row.resets_at,
                },
            })
        })
        .collect();
}

/// Whether a request could be sent now, and why not. No prompt is sent.
pub(crate) async fn info(setup: &Setup) -> Info {
    let installed = setup.antigravity.iter().any(|p| p.is_file());
    let mut found = Found::default();
    let mut version = None;
    let checked = async {
        let (binary, reported) = find(setup).await?;
        version = Some(reported);
        sandbox::require(setup)?;
        let mut acp = contained(setup, &binary, "Status check.")?;
        let opened = acp.open(&mut found).await;
        acp.pipe.stop().await;
        opened?;
        report(&usage(setup, &binary).await?, &mut found);
        // Nothing to offer if every model's quota is used up.
        match found.models.iter().all(|model| model.problem.is_some()) {
            true => Err(Error::Quota(None)),
            false => Ok(()),
        }
    }
    .await;
    Info::new(
        Provider::Antigravity,
        installed,
        version,
        found,
        checked.err(),
    )
}

#[cfg(all(test, unix))]
mod tests;
