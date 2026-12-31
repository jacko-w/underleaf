//! Runs the author's own signed-in Claude Code, locked down to text in and text out.
//!
//! The process gets a cleared environment (no API keys or other providers), an empty working
//! directory and no tools, except that a research conversation gets exactly the four read-only
//! tools of `tools.rs`, answered over the same pipes. Before any text is written to it, it must
//! show a subscription, extra usage turned off, quota left and nothing extra loaded; before a
//! later message of a conversation, a new process must. Whenever that is unclear, nothing is sent. Errors are fixed text: nothing the process printed, and no
//! manuscript text, reaches them.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;
use tokio::time::{sleep, sleep_until, timeout, Instant};

use super::tools::{self, Tools};

/// Older versions lack the options that lock the process down.
const MINIMUM: (u32, u32, u32) = (2, 1, 358);
const MAX_LINE: usize = 2 * 1024 * 1024;
const MAX_REPLY: usize = 200_000;
/// How long the process gets to end after SIGTERM.
const GRACE: Duration = Duration::from_secs(1);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(20);
const TURN_TIMEOUT: Duration = Duration::from_secs(180);
/// Built-in and MCP tools the process may offer without a tool set: none.
const TOOLS: [&str; 0] = [];
/// How long an interrupted turn gets to end before the process is killed.
const INTERRUPT_GRACE: Duration = Duration::from_secs(2);
/// Claude Code may list the tools a moment after it connects to them.
const TOOL_CHECKS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Model {
    Sonnet,
    Opus,
    Haiku,
}

impl Model {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Sonnet => "sonnet",
            Self::Opus => "opus",
            Self::Haiku => "haiku",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Error {
    Unavailable,
    SignedOut,
    ApiBilling,
    ExtraUsage,
    /// When the limit resets, in seconds since 1970.
    Quota(Option<i64>),
    Tools,
    /// What the conversation may read became less.
    Narrowed,
    /// Tools were called far more often than one question allows.
    Limit,
    Stopped,
    Failed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "Install or update Claude Code to use this.",
            Self::SignedOut => "Sign in to Claude Code in Terminal, then try again.",
            Self::ApiBilling => "Underleaf only uses a Claude subscription.",
            Self::ExtraUsage => {
                "Turn off extra usage in your Claude account so this cannot cost money."
            }
            Self::Quota(resets) => {
                return match resets.and_then(local_time) {
                    Some(time) => write!(f, "Claude limit reached. Resets at {time}."),
                    None => f.write_str("Claude limit reached. Try again later."),
                }
            }
            Self::Tools => "Claude Code offered tools Underleaf does not allow. Nothing was used.",
            Self::Narrowed => "What Claude may read changed, so this conversation was closed.",
            Self::Limit => {
                "Claude kept calling tools past the limit, so this conversation was closed."
            }
            Self::Stopped => "Stopped.",
            Self::Failed => "Claude Code could not complete the request.",
        })
    }
}

/// `14:30` in local time, with the weekday when that is more than a day away.
#[cfg(unix)]
fn local_time(at: i64) -> Option<String> {
    let time = libc::time_t::try_from(at).ok()?;
    // SAFETY: `tm` is plain data that `localtime_r` fills in; both pointers are valid.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return None;
        }
        tm
    };
    let clock = format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    if at - now < 24 * 60 * 60 {
        return Some(clock);
    }
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].get(tm.tm_wday as usize)?;
    Some(format!("{day} {clock}"))
}

#[cfg(not(unix))]
fn local_time(_: i64) -> Option<String> {
    None
}

/// Seconds since 1970 of an ISO 8601 time such as `2026-12-30T14:30:00.5+00:00`.
fn timestamp(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let zone = text
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = if zone == "Z" {
        0
    } else {
        let sign = match zone.get(..1)? {
            "+" => 1,
            "-" => -1,
            _ => return None,
        };
        let hours: i64 = zone.get(1..3)?.parse().ok()?;
        let minutes: i64 = zone.get(4..6)?.parse().ok()?;
        sign * (hours * 3600 + minutes * 60)
    };
    // Days since 1970 of a date in the Gregorian calendar, counting years from March.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

// ---------------------------------------------------------------------------
// Finding the program
// ---------------------------------------------------------------------------

/// Where to look and how long to wait. Tests point this at a fake program and a fake home.
#[derive(Clone)]
pub(crate) struct Setup {
    candidates: Vec<PathBuf>,
    home: PathBuf,
    pub(crate) turn_timeout: Duration,
}

impl Setup {
    pub(crate) fn from_env() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        // Stopping a whole process group is only implemented for Unix.
        let candidates = match &home {
            Some(home) if cfg!(unix) => std::env::var_os("UNDERLEAF_CLAUDE_BIN")
                .map(PathBuf::from)
                .into_iter()
                .chain([home.join(".local/bin/claude")])
                .chain(["/opt/homebrew/bin/claude", "/usr/local/bin/claude"].map(PathBuf::from))
                .chain(
                    std::env::var_os("PATH")
                        .iter()
                        .flat_map(std::env::split_paths)
                        .map(|dir| dir.join("claude")),
                )
                .filter(|p| p.is_absolute())
                .collect(),
            _ => Vec::new(),
        };
        Self {
            candidates,
            home: home.unwrap_or_default(),
            turn_timeout: TURN_TIMEOUT,
        }
    }
}

/// The command with nothing inherited but what signing in needs: no keys, tokens or providers.
fn command(setup: &Setup, binary: &Path) -> Command {
    let mut command = Command::new(binary);
    command.env_clear().env("HOME", &setup.home);
    for name in ["USER", "LOGNAME", "TMPDIR", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut path = binary
        .parent()
        .map(|p| p.as_os_str().to_owned())
        .unwrap_or_default();
    path.push(OsString::from(":/usr/bin:/bin:/usr/sbin:/sbin"));
    command
        .env("PATH", path)
        // Without this and the empty directory, `@path` in the text reads that file.
        .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
        .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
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
    let dir = Scratch::new().ok()?;
    let mut group = Group::spawn(
        command(setup, binary)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped()),
        dir,
    )
    .ok()?;
    let mut stdout = group.child.stdout.take()?.take(1024);
    let mut output = String::new();
    let success = timeout(CONTROL_TIMEOUT, async {
        stdout.read_to_string(&mut output).await.ok()?;
        Some(group.child.wait().await.ok()?.success())
    })
    .await
    .ok()??;
    success.then(|| version_number(&output))?
}

/// The first install that is new enough; there may be several.
async fn find(setup: &Setup) -> Result<(PathBuf, String), Error> {
    for binary in &setup.candidates {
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

// ---------------------------------------------------------------------------
// The process and what it leaves behind
// ---------------------------------------------------------------------------

#[cfg(unix)]
fn random() -> io::Result<[u8; 16]> {
    let mut bytes = [0u8; 16];
    io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut bytes)?;
    Ok(bytes)
}

#[cfg(not(unix))]
fn random() -> io::Result<[u8; 16]> {
    Err(io::ErrorKind::Unsupported.into())
}

/// A random version 4 UUID.
fn uuid() -> io::Result<String> {
    let mut bytes = random()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// A new, empty, private directory, removed again on drop.
pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("ul-{}", uuid()?));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Running process groups and their directories, so quitting leaves neither behind.
static LIVE: Mutex<BTreeMap<u32, PathBuf>> = Mutex::new(BTreeMap::new());

fn live() -> MutexGuard<'static, BTreeMap<u32, PathBuf>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Zero and one stand for other processes, so they are never signalled.
#[cfg(unix)]
fn signal(group: u32, signal: i32) -> bool {
    let Ok(group) = libc::pid_t::try_from(group) else {
        return false;
    };
    // SAFETY: `killpg` takes plain integers.
    group > 1 && unsafe { libc::killpg(group, signal) } == 0
}

#[cfg(unix)]
fn kill_group(group: u32) {
    signal(group, libc::SIGKILL);
}

#[cfg(not(unix))]
fn kill_group(_: u32) {}

/// Kills every process still running, without waiting. For when the app quits.
pub(crate) fn kill_all() {
    for (&group, dir) in live().iter() {
        kill_group(group);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A child in its own process group. Dropping it kills whatever is left of the group.
pub(super) struct Group {
    pub(super) child: Child,
    /// Zero once the whole group is known to be gone.
    id: u32,
    _dir: Scratch,
}

impl Group {
    pub(super) fn spawn(command: &mut Command, dir: Scratch) -> io::Result<Self> {
        let mut live = live();
        let child = command.current_dir(&dir.0).spawn()?;
        let id = child.id().unwrap_or(0);
        live.insert(id, dir.0.clone());
        Ok(Self {
            child,
            id,
            _dir: dir,
        })
    }

    /// Asks the group to end, then kills it.
    async fn stop(&mut self) {
        #[cfg(unix)]
        {
            signal(self.id, libc::SIGTERM);
            let deadline = Instant::now() + GRACE;
            while Instant::now() < deadline {
                if !matches!(self.child.try_wait(), Ok(None)) && !signal(self.id, 0) {
                    live().remove(&self.id);
                    self.id = 0;
                    return;
                }
                sleep(Duration::from_millis(20)).await;
            }
        }
        kill_group(self.id);
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        kill_group(self.id);
        live().remove(&self.id);
    }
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
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub(crate) found: bool,
    pub(crate) version: Option<String>,
    pub(crate) signed_in: bool,
    pub(crate) plan: Option<String>,
    pub(crate) five_hour: Option<Window>,
    pub(crate) seven_day: Option<Window>,
    pub(crate) problem: Option<String>,
}

/// One usage limit: percent used and when it starts again.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Window {
    pub(crate) used: f64,
    pub(crate) resets_at: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) text: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    /// The model Claude Code reported.
    pub(crate) model: String,
    /// The author stopped it and Claude Code ended the turn cleanly.
    pub(crate) interrupted: bool,
}

/// What a turn shows while it runs.
pub(crate) enum Progress<'a> {
    Model(&'a str),
    Text(&'a str),
}

pub(crate) struct Session {
    group: Group,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    id: String,
    home: PathBuf,
    requests: u32,
    /// Whether this process was given the research tools.
    tooled: bool,
    /// The line being read, kept so that reading can be interrupted without losing any of it.
    line: Vec<u8>,
}

impl Session {
    fn spawn(
        setup: &Setup,
        binary: &Path,
        model: Model,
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
                model.name(),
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
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if tooled {
            command.args(["--allowedTools", &tools::ALLOWED.join(",")]);
        }
        let mut group = Group::spawn(&mut command, dir)?;
        let missing = || io::Error::from(io::ErrorKind::BrokenPipe);
        let stdin = group.child.stdin.take().ok_or_else(missing)?;
        let stdout = group.child.stdout.take().ok_or_else(missing)?;
        Ok(Self {
            stdin: Some(stdin),
            stdout: BufReader::new(stdout),
            group,
            id,
            home: setup.home.clone(),
            requests: 0,
            tooled,
            line: Vec::new(),
        })
    }

    /// Ends the process group and removes what it left.
    pub(crate) async fn stop(mut self) {
        // Closing stdin also ends Claude Code.
        self.stdin = None;
        self.group.stop().await;
    }

    async fn write(&mut self, message: &Value) -> Result<(), Error> {
        let mut line = serde_json::to_vec(message).map_err(|_| Error::Failed)?;
        line.push(b'\n');
        let stdin = self.stdin.as_mut().ok_or(Error::Failed)?;
        stdin.write_all(&line).await.map_err(|_| Error::Failed)?;
        stdin.flush().await.map_err(|_| Error::Failed)
    }

    /// The next message. The end of the output is a failure: something was still expected.
    async fn read(&mut self) -> Result<Value, Error> {
        loop {
            let buffer = self.stdout.fill_buf().await.map_err(|_| Error::Failed)?;
            if buffer.is_empty() {
                return Err(Error::Failed);
            }
            let end = buffer.iter().position(|&b| b == b'\n');
            let take = end.map_or(buffer.len(), |i| i + 1);
            if self.line.len() + take > MAX_LINE {
                return Err(Error::Failed);
            }
            self.line.extend_from_slice(&buffer[..take]);
            self.stdout.consume(take);
            if end.is_some() {
                let line = std::mem::take(&mut self.line);
                if !line.trim_ascii().is_empty() {
                    return serde_json::from_slice(&line).map_err(|_| Error::Failed);
                }
            }
        }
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
        self.write(&json!({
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
        self.write(&message).await?;
        Ok(id)
    }

    async fn control(&mut self, request: Value, tools: &mut dyn Tools) -> Result<Value, Error> {
        let exchange = async {
            let id = self.request(request).await?;
            loop {
                let mut message = self.read().await?;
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
    async fn handshake(&mut self, status: &mut Status, tools: &mut dyn Tools) -> Result<(), Error> {
        // The reply names the account; only the plan is kept.
        let plan = plan(
            &self
                .control(json!({ "subtype": "initialize", "hooks": null }), tools)
                .await?["account"],
        )?;
        status.signed_in = true;
        status.plan = Some(plan);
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
        self.write(&json!({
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
                message = self.read() => message?,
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
        kill_group(self.group.id);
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

fn check_usage(usage: &Value, status: &mut Status) -> Result<(), Error> {
    if usage["rate_limits_available"] != true {
        return Err(Error::Failed);
    }
    let limits = &usage["rate_limits"];
    let window = |name: &str| {
        let window = &limits[name];
        Some(Window {
            used: window["utilization"].as_f64()?,
            resets_at: window["resets_at"].as_str().map(str::to_owned),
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
    let full: Vec<Option<i64>> = [five_hour, seven_day]
        .iter()
        .filter(|w| w.used >= 100.0)
        .map(|w| w.resets_at.as_deref().and_then(timestamp))
        .collect();
    match full.into_iter().max() {
        Some(resets) => Err(Error::Quota(resets)),
        None => Ok(()),
    }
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

/// Resolves once `cancel` is set.
pub(crate) async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Finds Claude Code, starts it and runs the handshake. Sends no text. With `tools` the process
/// is given the research tools.
pub(crate) async fn start(
    setup: &Setup,
    model: Model,
    instructions: &str,
    status: &mut Status,
    tools: Option<&mut dyn Tools>,
    cancel: &mut watch::Receiver<bool>,
) -> Result<Session, Error> {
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
        Session::spawn(setup, &binary, model, instructions, tooled).map_err(|_| Error::Failed)?;
    let checked = tokio::select! {
        checked = session.handshake(status, tools) => checked,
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
    model: Model,
    instructions: &str,
    input: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply, Error> {
    let mut status = Status::default();
    let mut session = start(setup, model, instructions, &mut status, None, &mut cancel).await?;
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
    model: Model,
    status: &mut Status,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    let session = start(setup, model, "Status check.", status, None, cancel).await?;
    session.stop().await;
    Ok(())
}

/// Whether a request could be sent now, and why not.
pub(crate) async fn status(setup: &Setup) -> Status {
    let mut status = Status::default();
    let (_keep, mut cancel) = watch::channel(false);
    if let Err(error) = check(setup, Model::Sonnet, &mut status, &mut cancel).await {
        status.problem = Some(error.to_string());
    }
    status
}

#[cfg(all(test, unix))]
pub(super) mod tests;
