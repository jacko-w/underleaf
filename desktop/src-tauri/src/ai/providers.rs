//! The three command-line tools Underleaf can drive, what each reports, and signing in and out.
//! Only the author's own installed and signed-in tools are used, never a key, and nothing here
//! picks a tool, model or effort on the author's behalf.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::process::{
    self, cancelled, Error, Group, Progress, Reply, Scratch, Window, TURN_TIMEOUT,
};
use super::tools::Tools;
use super::{agent, antigravity, codex};
use crate::{err, CmdResult};

/// How long the author gets to finish signing in.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const BUSY: &str = "A sign-in is already in progress.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Provider {
    Claude,
    Codex,
    Antigravity,
}

impl Provider {
    /// The program's name.
    pub(crate) fn tool(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            _ => self.tool(),
        }
    }

    pub(crate) fn subscription(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "ChatGPT",
            Self::Antigravity => "Google",
        }
    }

    /// Whether it can hold a research conversation.
    pub(crate) fn chats(self) -> bool {
        self != Self::Antigravity
    }

    /// What signs in from Terminal.
    fn login_command(self) -> &'static str {
        match self {
            Self::Claude => "claude auth login --claudeai",
            Self::Codex => "codex login",
            Self::Antigravity => "agy login",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Self::Claude => "https://claude.com/product/claude-code",
            Self::Codex => "https://openai.com/codex/",
            Self::Antigravity => "https://antigravity.google/",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max]
            .into_iter()
            .find(|effort| effort.as_str() == text)
    }

    /// The levels Underleaf offers among those reported. Others, such as `ultra`, are left out.
    pub(crate) fn offered<'a>(reported: impl Iterator<Item = &'a str>) -> Vec<Self> {
        let mut efforts: Vec<Self> = reported.filter_map(Self::parse).collect();
        efforts.sort_unstable();
        efforts.dedup();
        efforts
    }
}

/// Who is asked, with which model and how hard it thinks. Without an effort the model's own
/// default is used.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Choice {
    pub(crate) provider: Provider,
    pub(crate) model: String,
    pub(crate) effort: Option<Effort>,
}

impl Choice {
    /// A model name that is safe on a command line: it comes from the page.
    pub(crate) fn safe(&self) -> Result<(), Error> {
        let model = self.model.as_bytes();
        (model.first().is_some_and(u8::is_ascii_alphanumeric)
            && model.len() <= 80
            && model
                .iter()
                .all(|&c| c.is_ascii_alphanumeric() || b"._-[]".contains(&c)))
        .then_some(())
        .ok_or(Error::Choice)
    }

    /// The model and effort are among those the tool itself reports, or nothing is sent.
    pub(crate) fn offered(&self, models: &[Model]) -> Result<(), Error> {
        let model = models.iter().find(|model| model.id == self.model);
        model
            .filter(|model| self.effort.is_none_or(|e| model.efforts.contains(&e)))
            .map(|_| ())
            .ok_or(Error::Choice)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Model {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) efforts: Vec<Effort>,
    /// Why it cannot be used now.
    pub(crate) problem: Option<String>,
}

impl Model {
    pub(crate) fn new(id: &str, name: &str, efforts: Vec<Effort>) -> Self {
        Self {
            id: id.to_owned(),
            name: name.chars().take(60).collect(),
            efforts,
            problem: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Limit {
    pub(crate) label: String,
    #[serde(flatten)]
    pub(crate) window: Window,
}

/// What a tool has shown about the account, as far as its checks got.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) signed_in: bool,
    pub(crate) plan: Option<String>,
    pub(crate) limits: Vec<Limit>,
    pub(crate) models: Vec<Model>,
}

/// One provider, for the settings page and the pickers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Info {
    pub(crate) provider: Provider,
    pub(crate) installed: bool,
    pub(crate) version: Option<String>,
    pub(crate) signed_in: bool,
    pub(crate) plan: Option<String>,
    pub(crate) limits: Vec<Limit>,
    pub(crate) models: Vec<Model>,
    /// Whether it can hold a research conversation.
    pub(crate) chat: bool,
    /// Why nothing can be sent to it.
    pub(crate) problem: Option<String>,
}

impl Info {
    pub(crate) fn new(
        provider: Provider,
        installed: bool,
        version: Option<String>,
        found: Found,
        problem: Option<Error>,
    ) -> Self {
        Self {
            provider,
            installed,
            version,
            signed_in: found.signed_in,
            plan: found.plan,
            limits: found.limits,
            models: found.models,
            chat: provider.chats(),
            problem: problem.map(|error| error.message(provider)),
        }
    }
}

// ---------------------------------------------------------------------------
// Finding the programs
// ---------------------------------------------------------------------------

/// Where to look and how long to wait. Tests point this at fake programs and a fake home.
#[derive(Clone)]
pub(crate) struct Setup {
    pub(crate) claude: Vec<PathBuf>,
    pub(crate) codex: Vec<PathBuf>,
    pub(crate) antigravity: Vec<PathBuf>,
    pub(crate) home: PathBuf,
    /// Opens the browser for the Codex sign-in.
    pub(crate) opener: PathBuf,
    pub(crate) turn_timeout: Duration,
    pub(crate) login_timeout: Duration,
    /// Lets the tests run shell scripts in place of the programs.
    #[cfg(test)]
    pub(crate) uncontained: bool,
}

impl Setup {
    pub(crate) fn from_env() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let candidates = |variable: &str, name: &str| -> Vec<PathBuf> {
            // Stopping a whole process group is only implemented for Unix.
            let Some(home) = home.as_ref().filter(|_| cfg!(unix)) else {
                return Vec::new();
            };
            std::env::var_os(variable)
                .map(PathBuf::from)
                .into_iter()
                .chain([home.join(".local/bin").join(name)])
                .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(|dir| Path::new(dir).join(name)))
                .chain(
                    std::env::var_os("PATH")
                        .iter()
                        .flat_map(std::env::split_paths)
                        .map(|dir| dir.join(name)),
                )
                .filter(|p| p.is_absolute())
                .collect()
        };
        Self {
            claude: candidates("UNDERLEAF_CLAUDE_BIN", "claude"),
            codex: candidates("UNDERLEAF_CODEX_BIN", "codex"),
            antigravity: candidates("UNDERLEAF_AGY_BIN", "agy"),
            home: home.unwrap_or_default(),
            opener: "/usr/bin/open".into(),
            turn_timeout: TURN_TIMEOUT,
            login_timeout: LOGIN_TIMEOUT,
            #[cfg(test)]
            uncontained: false,
        }
    }
}

#[cfg(test)]
impl Setup {
    /// No programs yet, run without a sandbox, with a home and an opener in `root`.
    pub(crate) fn fake(root: &Path) -> Self {
        Self {
            claude: Vec::new(),
            codex: Vec::new(),
            antigravity: Vec::new(),
            home: root.join("home"),
            opener: root.join("opener"),
            turn_timeout: Duration::from_secs(20),
            login_timeout: Duration::from_secs(20),
            uncontained: true,
        }
    }
}

/// Whether the file is a native macOS program rather than a script that starts one.
fn native(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| io::Read::read_exact(&mut file, &mut magic))
        .is_ok()
        && matches!(
            magic,
            [0xcf | 0xce, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
        )
}

fn contained_program(_setup: &Setup, path: &Path) -> bool {
    #[cfg(test)]
    if _setup.uncontained {
        return true;
    }
    native(path)
}

/// Three numbers separated by dots, and nothing else.
pub(super) fn version_number(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}

/// The first install, links resolved, that is a native program and new enough.
pub(super) async fn find_native(
    setup: &Setup,
    candidates: &[PathBuf],
    minimum: (u32, u32, u32),
    version: fn(&str) -> Option<(u32, u32, u32)>,
) -> Result<(PathBuf, String), Error> {
    let mut script = false;
    for candidate in candidates {
        let Ok(binary) = candidate.canonicalize() else {
            continue;
        };
        if !binary.is_file() {
            continue;
        }
        if !contained_program(setup, &binary) {
            script = true;
            continue;
        }
        let printed =
            process::output(process::command(setup, &binary).arg("--version"), 1024).await;
        if let Some((major, minor, patch)) = printed
            .and_then(|printed| version(printed.trim()))
            .filter(|found| *found >= minimum)
        {
            return Ok((binary, format!("{major}.{minor}.{patch}")));
        }
    }
    Err(if script {
        Error::NotNative
    } else {
        Error::Unavailable
    })
}

// ---------------------------------------------------------------------------
// Requests and conversations
// ---------------------------------------------------------------------------

/// One request and its reply, from a new process that is gone when this returns.
pub(crate) async fn ask(
    setup: &Setup,
    choice: &Choice,
    instructions: &str,
    input: &str,
    cancel: watch::Receiver<bool>,
) -> Result<Reply, Error> {
    choice.safe()?;
    match choice.provider {
        Provider::Claude => agent::ask(setup, choice, instructions, input, cancel).await,
        Provider::Codex => codex::ask(setup, choice, instructions, input, cancel).await,
        Provider::Antigravity => antigravity::ask(setup, choice, instructions, input, cancel).await,
    }
}

/// The process of a research conversation.
pub(crate) enum Session {
    Claude(Box<agent::Session>),
    Codex(Box<codex::Session>),
}

impl Session {
    /// Starts a process that has the research tools and has passed every check. Sends no text.
    pub(crate) async fn start(
        setup: &Setup,
        choice: &Choice,
        instructions: &str,
        tools: &mut dyn Tools,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        choice.safe()?;
        match choice.provider {
            Provider::Claude => agent::start(
                setup,
                Some(choice),
                instructions,
                &mut agent::Status::default(),
                Some(tools),
                cancel,
            )
            .await
            .map(|session| Self::Claude(Box::new(session))),
            Provider::Codex => codex::start(setup, choice, instructions, true, cancel)
                .await
                .map(|session| Self::Codex(Box::new(session))),
            Provider::Antigravity => Err(Error::NoChat),
        }
    }

    /// The account and limits, checked again before a later message.
    pub(crate) async fn recheck(
        &mut self,
        setup: &Setup,
        choice: &Choice,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(), Error> {
        match self {
            // A Claude Code that has had a turn no longer says whether extra usage is on.
            Self::Claude(_) => {
                agent::check(setup, Some(choice), &mut agent::Status::default(), cancel).await
            }
            Self::Codex(session) => tokio::select! {
                biased;
                () = cancelled(cancel) => Err(Error::Stopped),
                checked = session.recheck() => checked,
            },
        }
    }

    pub(crate) async fn turn(
        &mut self,
        content: &str,
        tools: &mut dyn Tools,
        progress: &mut (dyn FnMut(Progress) + Send),
        interrupt: &mut watch::Receiver<bool>,
    ) -> Result<Reply, Error> {
        match self {
            Self::Claude(session) => session.turn(content, tools, progress, interrupt).await,
            Self::Codex(session) => session.turn(content, tools, progress, interrupt).await,
        }
    }

    /// Ends the process group and removes what it left.
    pub(crate) async fn stop(self) {
        match self {
            Self::Claude(session) => session.stop().await,
            Self::Codex(session) => session.stop().await,
        }
    }
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

async fn claude_info(setup: &Setup) -> Info {
    let installed = setup.claude.iter().any(|p| p.is_file());
    let status = agent::status(setup).await;
    let limits = [
        ("5-hour limit", status.five_hour),
        ("Weekly limit", status.seven_day),
    ]
    .into_iter()
    .filter_map(|(label, window)| {
        Some(Limit {
            label: label.into(),
            window: window?,
        })
    })
    .collect();
    let found = Found {
        signed_in: status.signed_in,
        plan: status.plan,
        limits,
        models: status.models,
    };
    let mut info = Info::new(Provider::Claude, installed, status.version, found, None);
    info.problem = status.problem;
    info
}

/// What each provider reports. No prompt is sent.
pub(crate) async fn infos(setup: &Setup) -> Vec<Info> {
    let (claude, codex, antigravity) = tokio::join!(
        claude_info(setup),
        codex::info(setup),
        antigravity::info(setup)
    );
    vec![claude, codex, antigravity]
}

// ---------------------------------------------------------------------------
// Signing in and out
// ---------------------------------------------------------------------------

/// Runs a command of a tool's own to its end. Nothing it prints is read.
async fn run(
    command: &mut Command,
    limit: Duration,
    cancel: &mut watch::Receiver<bool>,
) -> Result<(), Error> {
    if *cancel.borrow() {
        return Err(Error::Stopped);
    }
    let dir = Scratch::new().map_err(|_| Error::Failed)?;
    let mut group = Group::spawn(command.stdin(Stdio::null()).stdout(Stdio::null()), dir)
        .map_err(|_| Error::Failed)?;
    let ended = tokio::select! {
        status = group.child.wait() => {
            status.ok().filter(std::process::ExitStatus::success).map(drop).ok_or(Error::Failed)
        }
        () = cancelled(cancel) => Err(Error::Stopped),
        () = sleep(limit) => Err(Error::Failed),
    };
    if ended.is_err() {
        group.stop().await;
    }
    ended
}

/// A sign-in command of Claude Code or Antigravity, which opens the browser itself.
async fn command_of(setup: &Setup, provider: Provider, action: &str) -> Result<Command, Error> {
    Ok(match (provider, action) {
        (Provider::Claude, _) => {
            let (binary, _) = agent::find(setup).await?;
            let mut command = agent::command(setup, &binary);
            command.args(["auth", action]);
            if action == "login" {
                command.arg("--claudeai");
            }
            command
        }
        _ => {
            let (binary, _) = antigravity::find(setup).await?;
            let mut command = antigravity::plain(setup, &binary);
            command.arg(action);
            command
        }
    })
}

pub(crate) async fn sign_in(
    setup: &Setup,
    provider: Provider,
    cancel: &mut watch::Receiver<bool>,
) -> CmdResult<()> {
    let done = match provider {
        Provider::Codex => codex::sign_in(setup, cancel).await,
        _ => match command_of(setup, provider, "login").await {
            Ok(mut command) => run(&mut command, setup.login_timeout, cancel).await,
            Err(error) => Err(error),
        },
    };
    done.map_err(|error| match error {
        Error::Failed => format!(
            "Sign-in did not finish. You can run `{}` in Terminal instead.",
            provider.login_command()
        ),
        error => error.message(provider),
    })
}

pub(crate) async fn sign_out(setup: &Setup, provider: Provider) -> CmdResult<()> {
    let done = match provider {
        Provider::Codex => codex::sign_out(setup).await,
        _ => match command_of(setup, provider, "logout").await {
            Ok(mut command) => {
                let (_keep, mut cancel) = watch::channel(false);
                run(&mut command, process::CONTROL_TIMEOUT, &mut cancel).await
            }
            Err(error) => Err(error),
        },
    };
    done.map_err(|error| error.message(provider))
}

/// Stops the sign-in in progress. There is at most one.
static SIGNING_IN: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);

fn signing_in() -> MutexGuard<'static, Option<watch::Sender<bool>>> {
    SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Marks the sign-in as finished, however it ended.
struct SigningIn;

impl Drop for SigningIn {
    fn drop(&mut self) {
        *signing_in() = None;
    }
}

#[tauri::command]
pub(crate) async fn ai_providers() -> Vec<Info> {
    infos(&Setup::from_env()).await
}

#[tauri::command]
pub(crate) async fn ai_sign_in(provider: Provider) -> CmdResult<()> {
    let mut cancel = {
        let mut running = signing_in();
        if running.is_some() {
            return Err(BUSY.into());
        }
        let (stop, stopped) = watch::channel(false);
        *running = Some(stop);
        stopped
    };
    let _running = SigningIn;
    // The account may change: nothing prepared or open may carry over.
    super::clear();
    sign_in(&Setup::from_env(), provider, &mut cancel).await
}

#[tauri::command]
pub(crate) fn ai_sign_in_cancel() {
    if let Some(stop) = signing_in().as_ref() {
        let _ = stop.send(true);
    }
}

#[tauri::command]
pub(crate) async fn ai_sign_out(provider: Provider) -> CmdResult<()> {
    super::clear();
    sign_out(&Setup::from_env(), provider).await
}

/// The maker's page about a tool. The address is fixed: nothing comes from the page.
#[tauri::command]
pub(crate) async fn ai_provider_page(provider: Provider) -> CmdResult<()> {
    let setup = Setup::from_env();
    let mut command = process::command(&setup, &setup.opener);
    timeout(
        process::CONTROL_TIMEOUT,
        command.arg(provider.page()).status(),
    )
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(())
}
