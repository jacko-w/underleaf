//! What the three command-line tools share: private scratch folders, process groups that leave
//! nothing behind, JSON lines over pipes and errors that name the tool. Error text is fixed:
//! nothing a process printed, and no manuscript text, reaches it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;
use tokio::time::{sleep, timeout, Instant};

use super::providers::{Provider, Setup};

const MAX_LINE: usize = 2 * 1024 * 1024;
pub(super) const MAX_REPLY: usize = 200_000;
/// How long the process gets to end after SIGTERM.
const GRACE: Duration = Duration::from_secs(1);
pub(super) const CONTROL_TIMEOUT: Duration = Duration::from_secs(20);
pub(super) const TURN_TIMEOUT: Duration = Duration::from_secs(180);
/// How long an interrupted turn gets to end before the process is killed.
pub(super) const INTERRUPT_GRACE: Duration = Duration::from_secs(2);
/// A scratch folder this old was left by a run that never finished.
const LEFTOVER: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Error {
    Unavailable,
    /// Codex installed as a script, which the sandbox cannot run.
    NotNative,
    NeedsMac,
    SignedOut,
    ApiBilling,
    ExtraUsage,
    Credits,
    /// The subscription could not be told apart from one that is billed by use.
    Plan,
    /// When the limit resets, in seconds since 1970.
    Quota(Option<i64>),
    /// The saved model or effort is not in the reported list.
    Choice,
    /// The tool changed model on its own.
    Rerouted,
    Tools,
    /// What the conversation may read became less.
    Narrowed,
    /// Tools were called far more often than one question allows.
    Limit,
    NoChat,
    Stopped,
    Failed,
}

impl Error {
    pub(crate) fn message(&self, provider: Provider) -> String {
        let (tool, name) = (provider.tool(), provider.name());
        match self {
            Self::Unavailable => format!("Install or update {tool} to use this."),
            Self::NotNative => "Install the native Codex CLI.".into(),
            Self::NeedsMac => "Needs macOS.".into(),
            Self::SignedOut => format!("Sign in to {tool} in Settings, then try again."),
            Self::ApiBilling => format!(
                "Underleaf only uses a {} subscription.",
                provider.subscription()
            ),
            Self::ExtraUsage => {
                format!("Turn off extra usage in your {name} account so this cannot cost money.")
            }
            Self::Credits => {
                format!("{name} could spend credits, so Underleaf will not use it.")
            }
            Self::Plan => format!("Underleaf cannot confirm this {name} plan."),
            Self::Quota(resets) => match resets.and_then(local_time) {
                Some(time) => format!("{name} limit reached. Resets at {time}."),
                None => format!("{name} limit reached. Try again later."),
            },
            Self::Choice => "That model or effort is not available. Choose again.".into(),
            Self::Rerouted => format!("{name} switched models, so nothing was used."),
            Self::Tools => {
                format!("{tool} offered tools Underleaf does not allow. Nothing was used.")
            }
            Self::Narrowed => {
                format!("What {name} may read changed, so this conversation was closed.")
            }
            Self::Limit => {
                format!(
                    "{name} kept calling tools past the limit, so this conversation was closed."
                )
            }
            Self::NoChat => format!("{name} can do Grammar and Verify only."),
            Self::Stopped => "Stopped.".into(),
            Self::Failed => format!("{tool} could not complete the request."),
        }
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
    let now = SystemTime::now()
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
pub(super) fn timestamp(text: &str) -> Option<i64> {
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

/// One usage limit: percent used and when it starts again, in seconds since 1970.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Window {
    pub(crate) used: f64,
    pub(crate) resets_at: Option<i64>,
}

/// The latest reset among the windows that are used up, if any is.
pub(super) fn full<'a>(windows: impl Iterator<Item = &'a Window>) -> Result<(), Error> {
    let full: Vec<Option<i64>> = windows
        .filter(|w| w.used >= 100.0)
        .map(|w| w.resets_at)
        .collect();
    match full.into_iter().max() {
        Some(resets) => Err(Error::Quota(resets)),
        None => Ok(()),
    }
}

#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) text: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
    /// The model the tool reported.
    pub(crate) model: String,
    /// The author stopped it and the tool ended the turn cleanly.
    pub(crate) interrupted: bool,
}

/// What a turn shows while it runs.
pub(crate) enum Progress<'a> {
    Model(&'a str),
    Text(&'a str),
}

/// Resolves once `cancel` is set.
pub(crate) async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|stop| *stop).await.is_err() {
        std::future::pending::<()>().await;
    }
}

// ---------------------------------------------------------------------------
// Scratch folders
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
pub(super) fn uuid() -> io::Result<String> {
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

/// Whether a name is one that `Scratch` makes.
fn is_scratch(name: &str) -> bool {
    name.strip_prefix("ul-").is_some_and(|id| {
        id.len() == 36
            && id.char_indices().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            })
    })
}

/// Removes scratch folders left in `dir` by runs that never finished. A day old, so that a
/// request in progress in another copy of Underleaf keeps its own.
fn sweep(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry.metadata().is_ok_and(|found| {
            found.is_dir()
                && found
                    .modified()
                    .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > LEFTOVER))
        });
        if old && entry.file_name().to_str().is_some_and(is_scratch) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A new, empty, private directory, removed again on drop. Its path has no links in it.
pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new() -> io::Result<Self> {
        static SWEEP: Once = Once::new();
        let temp = std::env::temp_dir();
        SWEEP.call_once(|| sweep(&temp, SystemTime::now()));
        let path = temp.join(format!("ul-{}", uuid()?));
        Self::private(&path)?;
        let made = Self(path);
        // On macOS the temporary folder is behind a link, and a sandbox compares real paths.
        let real = made.0.canonicalize()?;
        let mut made = made;
        made.0 = real;
        Ok(made)
    }

    fn private(path: &Path) -> io::Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    /// Makes a folder inside it.
    pub(super) fn folder(&self, name: &str) -> io::Result<PathBuf> {
        let path = self.0.join(name);
        Self::private(&path)?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Process groups
// ---------------------------------------------------------------------------

/// Running process groups and their directories, so quitting leaves neither behind.
static LIVE: Mutex<BTreeMap<u32, PathBuf>> = Mutex::new(BTreeMap::new());

fn live() -> MutexGuard<'static, BTreeMap<u32, PathBuf>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The folder of a running group.
#[cfg(test)]
pub(super) fn registered(group: u32) -> Option<PathBuf> {
    live().get(&group).cloned()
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
pub(super) fn kill_group(group: u32) {
    signal(group, libc::SIGKILL);
}

#[cfg(not(unix))]
pub(super) fn kill_group(_: u32) {}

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
    pub(super) id: u32,
    dir: Scratch,
}

impl Group {
    pub(super) fn spawn(command: &mut Command, dir: Scratch) -> io::Result<Self> {
        let mut live = live();
        let child = command.current_dir(dir.path()).spawn()?;
        let id = child.id().unwrap_or(0);
        live.insert(id, dir.path().to_owned());
        Ok(Self { child, id, dir })
    }

    pub(super) fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// Asks the group to end, then kills it.
    pub(super) async fn stop(&mut self) {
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

/// The command with nothing inherited but what signing in needs: no keys, tokens or providers.
pub(super) fn command(setup: &Setup, program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().env("HOME", &setup.home);
    for name in ["USER", "LOGNAME", "TMPDIR", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("PATH", search_path(program))
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    command
}

pub(super) fn search_path(program: &Path) -> OsString {
    let mut path = program
        .parent()
        .map(|p| p.as_os_str().to_owned())
        .unwrap_or_default();
    path.push(OsString::from(":/usr/bin:/bin:/usr/sbin:/sbin"));
    path
}

/// What a short command printed, if it succeeded. Nothing is written to it.
pub(super) async fn output(command: &mut Command, limit: u64) -> Option<String> {
    let dir = Scratch::new().ok()?;
    let mut group = Group::spawn(command.stdin(Stdio::null()).stdout(Stdio::piped()), dir).ok()?;
    let mut stdout = group.child.stdout.take()?.take(limit);
    let mut output = String::new();
    let success = timeout(CONTROL_TIMEOUT, async {
        stdout.read_to_string(&mut output).await.ok()?;
        Some(group.child.wait().await.ok()?.success())
    })
    .await
    .ok()??;
    success.then_some(output)
}

/// A process spoken to in JSON lines.
pub(super) struct Pipe {
    pub(super) group: Group,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    /// The line being read, kept so that reading can be interrupted without losing any of it.
    line: Vec<u8>,
}

impl Pipe {
    pub(super) fn spawn(command: &mut Command, dir: Scratch) -> io::Result<Self> {
        let mut group = Group::spawn(command.stdin(Stdio::piped()).stdout(Stdio::piped()), dir)?;
        let missing = || io::Error::from(io::ErrorKind::BrokenPipe);
        let stdin = group.child.stdin.take().ok_or_else(missing)?;
        let stdout = group.child.stdout.take().ok_or_else(missing)?;
        Ok(Self {
            stdin: Some(stdin),
            stdout: BufReader::new(stdout),
            group,
            line: Vec::new(),
        })
    }

    pub(super) async fn write(&mut self, message: &Value) -> Result<(), Error> {
        let mut line = serde_json::to_vec(message).map_err(|_| Error::Failed)?;
        line.push(b'\n');
        let stdin = self.stdin.as_mut().ok_or(Error::Failed)?;
        stdin.write_all(&line).await.map_err(|_| Error::Failed)?;
        stdin.flush().await.map_err(|_| Error::Failed)
    }

    /// The next message. The end of the output is a failure: something was still expected.
    pub(super) async fn read(&mut self) -> Result<Value, Error> {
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

    /// Closes its input, which also ends each of the tools, then ends the group.
    pub(super) async fn stop(&mut self) {
        self.stdin = None;
        self.group.stop().await;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn sweeps_only_old_scratch_folders() {
        let root = Scratch::new().unwrap();
        let old = root.folder(&format!("ul-{}", uuid().unwrap())).unwrap();
        let other = root.folder("ul-notes").unwrap();
        let file = root.path().join(format!("ul-{}", uuid().unwrap()));
        std::fs::write(&file, "").unwrap();

        sweep(root.path(), SystemTime::now());
        assert!(old.exists(), "a new one stays");
        sweep(root.path(), SystemTime::now() + 2 * LEFTOVER);
        assert!(!old.exists());
        assert!(other.exists() && file.exists());
    }

    #[test]
    fn every_error_names_its_tool() {
        assert_eq!(
            Error::Quota(None).message(Provider::Codex),
            "Codex limit reached. Try again later."
        );
        assert_eq!(
            Error::Credits.message(Provider::Codex),
            "Codex could spend credits, so Underleaf will not use it."
        );
        assert_eq!(
            Error::Plan.message(Provider::Antigravity),
            "Underleaf cannot confirm this Antigravity plan."
        );
        assert_eq!(
            Error::Unavailable.message(Provider::Claude),
            "Install or update Claude Code to use this."
        );
        assert!(Error::Quota(Some(0))
            .message(Provider::Claude)
            .starts_with("Claude limit reached. Resets at "));
        assert_eq!(timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(timestamp("2026-03-01T01:00:00+01:00"), Some(1_772_323_200));
        assert_eq!(
            timestamp("2024-02-29T23:00:00.123-01:00"),
            Some(1_709_251_200)
        );
        assert_eq!(timestamp("soon"), None);
    }
}
