//! Fixed olcli commands. Authentication and session storage belong to olcli.
pub(crate) mod actions;
pub(crate) mod checkout;
pub(crate) mod pause;
pub(crate) mod sync;
#[cfg(test)]
mod testing;
use crate::AppState;
use pause::Exchange;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum BridgeError {
    Folder {
        message: &'static str,
    },
    Setup {
        message: &'static str,
    },
    SignInRequired,
    NoProject,
    Unlinked,
    /// The project is local only, so nothing may be exchanged with Overleaf.
    Incognito,
    SelectionMismatch,
    SyncInterrupted {
        completed: usize,
        reason: Box<BridgeError>,
    },
    Timeout,
    Failed {
        command: String,
        code: Option<i32>,
    },
    InvalidResponse {
        command: String,
        version: Option<String>,
        code: i32,
        line: usize,
        column: usize,
    },
}

type Result<T> = std::result::Result<T, BridgeError>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthStatus {
    signed_in: bool,
    account: Option<String>,
    projects: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Project {
    id: String,
    name: String,
    last_updated: String,
    archived: Option<bool>,
    trashed: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Review {
    #[serde(default, rename = "projectId")]
    project_id: String,
    #[serde(default)]
    pub(crate) refreshed: u64,
    #[serde(skip_deserializing, rename = "cacheFailed")]
    cache_failed: bool,
    comments: Vec<Comment>,
    changes: Vec<Change>,
}

/// What a cached comment thread says, without ids or who wrote it.
pub(crate) struct Thread {
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) selected_text: String,
    pub(crate) messages: Vec<String>,
}

impl Review {
    pub(crate) fn thread(&self, id: &str) -> Option<Thread> {
        let comment = self.comments.iter().find(|c| c.thread_id == id)?;
        Some(Thread {
            path: comment.location.path.clone(),
            line: comment.location.line,
            selected_text: comment.selected_text.clone(),
            messages: comment.messages.iter().map(|m| m.content.clone()).collect(),
        })
    }

    pub(crate) fn content_digest(&self) -> String {
        use sha2::{Digest, Sha256};
        let data = serde_json::to_vec(&(&self.comments, &self.changes)).unwrap();
        format!("{:x}", Sha256::digest(data))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    doc_id: String,
    path: String,
    position: usize,
    line: usize,
    column: usize,
    context: Option<Context>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Context {
    start_line: usize,
    end_line: usize,
    before: Vec<String>,
    line: String,
    after: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    thread_id: String,
    #[serde(flatten)]
    location: Location,
    selected_text: String,
    resolved: bool,
    messages: Vec<Message>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum Timestamp {
    Text(String),
    Number(f64),
}

#[derive(Debug, Deserialize, Serialize)]
struct Message {
    timestamp: Option<Timestamp>,
    id: String,
    content: String,
    user: Option<Author>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Author {
    name: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Change {
    timestamp: Option<String>,
    id: String,
    #[serde(flatten)]
    location: Location,
    kind: ChangeKind,
    text: String,
    author: Author,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum ChangeKind {
    Insert,
    Delete,
}

fn command() -> Result<Command> {
    // Finder doesn't inherit the shell PATH. The olcli shebang also needs node.
    let mut bins = Vec::new();
    if let Some(dir) = env::var_os("UNDERLEAF_OLCLI_BIN") {
        let dir = PathBuf::from(dir);
        if !dir.is_absolute() {
            return Err(BridgeError::Setup {
                message: "UNDERLEAF_OLCLI_BIN must be an absolute directory.",
            });
        }
        bins.push(dir);
    }
    // Tests may only ever reach their own mock, never an installed olcli.
    if cfg!(test) {
        bins.extend([PathBuf::from("/bin"), PathBuf::from("/usr/bin")]);
    } else {
        bins.extend([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
        if let Some(path) = env::var_os("PATH") {
            bins.extend(env::split_paths(&path).filter(|p| p.is_absolute()));
        }
    }
    let path = env::join_paths(bins).map_err(|_| BridgeError::Setup {
        message: "Invalid olcli search path.",
    })?;
    let mut cmd = Command::new("olcli");
    cmd.env("PATH", path)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    Ok(cmd)
}

const STATUS: &[&str] = &["auth", "status", "--json"];
const SIGN_IN: &[&str] = &["auth", "--browser"];
const PROJECTS: &[&str] = &["list", "--json"];
const REVIEW: &[&str] = &[
    "comments",
    "list",
    "--context",
    "2",
    "--changes",
    "--concurrency",
    "8",
    "--json",
];

// Only fixed arguments are safe to include in diagnostics.
fn command_label(args: &[&str]) -> String {
    match args {
        ["pull" | "download" | "edit" | "diff", ..] => args[0].into(),
        ["comments" | "changes", action, ..] if *action != "list" => args[..2].join(" "),
        _ => args.join(" "),
    }
}

fn check_exit(args: &[&str], code: Option<i32>) -> Result<()> {
    match code {
        Some(0) => Ok(()),
        Some(4) => Err(BridgeError::SignInRequired),
        _ => Err(BridgeError::Failed {
            command: command_label(args),
            code,
        }),
    }
}

async fn run(args: &[&str], root: Option<&Path>, _: &Exchange) -> Result<Vec<u8>> {
    let mut cmd = command()?;
    if let Some(root) = root {
        cmd.current_dir(root);
    }
    // olcli does not auto-detect Helium on macOS.
    #[cfg(target_os = "macos")]
    if args == SIGN_IN
        && env::var_os("OLCLI_BROWSER").is_none()
        && Path::new("/Applications/Helium.app").is_dir()
        && ![
            "Google Chrome",
            "Chromium",
            "Microsoft Edge",
            "Brave Browser",
        ]
        .iter()
        .any(|app| PathBuf::from(format!("/Applications/{app}.app")).is_dir())
    {
        cmd.env("OLCLI_BROWSER", "/Applications/Helium.app");
    }
    // olcli allows five minutes for interactive browser authentication.
    let limit = if args == SIGN_IN { 330 } else { 60 };
    let output = timeout(Duration::from_secs(limit), cmd.args(args).output())
        .await
        .map_err(|_| BridgeError::Timeout)?
        .map_err(|_| BridgeError::Setup {
            message: "Could not start olcli. Install @aloth/olcli and Node.js 22 or newer.",
        })?;
    if output.status.code() == Some(127) && output.stderr.starts_with(b"env: node:") {
        return Err(BridgeError::Setup {
            message: "olcli requires Node.js 22 or newer on PATH.",
        });
    }
    check_exit(args, output.status.code())?;
    Ok(output.stdout)
}

async fn read_json<T: DeserializeOwned>(
    args: &[&str],
    root: Option<&Path>,
    exchange: &Exchange,
) -> Result<T> {
    let stdout = run(args, root, exchange).await?;
    match serde_json::from_slice(&stdout) {
        Ok(value) => Ok(value),
        Err(error) => {
            // Raw output and even serde's error text can contain account or manuscript data.
            let version = run(&["--version"], None, exchange)
                .await
                .ok()
                .and_then(|v| String::from_utf8(v).ok())
                .map(|v| v.trim().to_owned());
            Err(invalid_response(args, version, error))
        }
    }
}

fn invalid_response(
    args: &[&str],
    version: Option<String>,
    error: serde_json::Error,
) -> BridgeError {
    BridgeError::InvalidResponse {
        command: command_label(args),
        version,
        code: 0,
        line: error.line(),
        column: error.column(),
    }
}

async fn status(records: &Path, open_root: Option<&Path>, now: u64) -> Result<AuthStatus> {
    let exchange = Exchange::account(records, open_root, now).await?;
    read_json(STATUS, None, &exchange).await
}

async fn sign_in(records: &Path, open_root: Option<&Path>, now: u64) -> Result<AuthStatus> {
    let exchange = Exchange::account(records, open_root, now).await?;
    run(SIGN_IN, None, &exchange).await?;
    read_json(STATUS, None, &exchange).await
}

async fn projects(records: &Path, open_root: Option<&Path>, now: u64) -> Result<Vec<Project>> {
    let exchange = Exchange::account(records, open_root, now).await?;
    read_json(PROJECTS, None, &exchange).await
}

#[tauri::command]
pub(crate) async fn overleaf_status(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<AuthStatus> {
    let records = pause::records_dir(&app)?;
    status(
        &records,
        state.open_root().as_deref(),
        crate::backups::now(),
    )
    .await
}

#[tauri::command]
pub(crate) async fn overleaf_sign_in(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<AuthStatus> {
    let records = pause::records_dir(&app)?;
    sign_in(
        &records,
        state.open_root().as_deref(),
        crate::backups::now(),
    )
    .await
}

#[tauri::command]
pub(crate) async fn overleaf_projects(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<Project>> {
    let records = pause::records_dir(&app)?;
    projects(
        &records,
        state.open_root().as_deref(),
        crate::backups::now(),
    )
    .await
}

/// The returned exchange is held until the caller has finished with the review.
async fn fetch_review(records: &Path, root: &Path) -> Result<(Review, Exchange)> {
    let exchange = Exchange::project(records, root).await?;
    let project_id = checkout::linked_id(root)?;
    let mut review: Review = read_json(REVIEW, Some(root), &exchange).await?;
    if checkout::linked_id(root)? != project_id {
        return Err(BridgeError::Unlinked);
    }
    review.project_id = project_id;
    review.refreshed = crate::backups::now();
    Ok((review, exchange))
}

#[tauri::command]
pub(crate) async fn overleaf_review(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Review> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    let (mut review, _exchange) = fetch_review(&pause::records_dir(&app)?, &root).await?;
    let cache_root = root.clone();
    let cache_data = serde_json::to_vec_pretty(&review).ok();
    review.cache_failed = match cache_data {
        Some(bytes) => tokio::task::spawn_blocking(move || {
            crate::backups::History::open(&app, &cache_root)?.cache_bytes(&bytes)
        })
        .await
        .map_err(|_| ())
        .and_then(|r| r.map_err(|_| ()))
        .is_err(),
        None => true,
    };
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_str, to_value};

    #[test]
    fn status_omits_credential_details() {
        let status: AuthStatus =
            from_str(include_str!("../../../fixtures/olcli/auth_in.json")).unwrap();
        assert_eq!(
            to_value(status).unwrap(),
            serde_json::json!({
                "signedIn": true, "account": null, "projects": 1
            })
        );
    }

    #[test]
    fn signed_out_and_failed_commands_are_distinct() {
        let status: AuthStatus =
            from_str(include_str!("../../../fixtures/olcli/auth_out.json")).unwrap();
        assert!(!status.signed_in);
        for args in [STATUS, PROJECTS, REVIEW] {
            assert!(matches!(
                check_exit(args, Some(4)),
                Err(BridgeError::SignInRequired)
            ));
            assert!(matches!(
                check_exit(args, Some(1)),
                Err(BridgeError::Failed { code: Some(1), .. })
            ));
        }
    }

    #[test]
    fn lists_projects() {
        let projects: Vec<Project> =
            from_str(include_str!("../../../fixtures/olcli/projects.json")).unwrap();
        assert_eq!(projects[0].name, "Sample");
        assert_eq!(projects[0].trashed, Some(false));
    }

    #[test]
    fn review_preserves_locations_and_context() {
        let review: Review =
            from_str(include_str!("../../../fixtures/olcli/comments_list.json")).unwrap();
        let ipc = to_value(review).unwrap();
        let thread = &ipc["comments"][0];
        assert_eq!(thread["threadId"], "thread");
        assert_eq!(thread["context"]["line"], "The sky is blue.");
        assert_eq!(thread["messages"][0]["user"]["first_name"], "Sam");
        assert_eq!(ipc["changes"][0]["kind"], "insert");
        assert_eq!(ipc["changes"][0]["line"], 2);
        assert_eq!(ipc["changes"][0]["path"], "main.tex");
    }

    #[test]
    fn empty_review_is_valid_but_missing_changes_is_not() {
        let review: Review = from_str(r#"{"comments":[],"changes":[]}"#).unwrap();
        assert!(review.comments.is_empty() && review.changes.is_empty());
        assert!(from_str::<Review>(r#"{"comments":[]}"#).is_err());
    }

    #[test]
    fn diagnostic_does_not_echo_invalid_values() {
        let error = from_str::<Review>(r#"{"comments":"private draft"}"#).unwrap_err();
        let report = invalid_response(REVIEW, Some("1.3.0".into()), error);
        let ipc = to_value(report).unwrap();
        assert_eq!(ipc["kind"], "invalidResponse");
        assert_eq!(ipc["version"], "1.3.0");
        assert!(!ipc.to_string().contains("private draft"));
    }
}
