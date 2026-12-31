use super::*;

use std::io::Write;
use std::process::Stdio;

use crate::ai::providers::Provider;

pub(in crate::ai) fn claude(model: &str) -> Choice {
    Choice {
        provider: Provider::Claude,
        model: model.into(),
        effort: None,
    }
}

pub(in crate::ai) const SECRET: &str = "Synthetic manuscript sentence about @/etc/hosts.";

/// A copy of the fake program, what it recorded and a home of its own.
pub(in crate::ai) struct Fake {
    pub(in crate::ai) root: PathBuf,
    pub(in crate::ai) setup: Setup,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fake {
    pub(in crate::ai) fn new(mode: &str) -> Self {
        let root = std::env::temp_dir().join(format!("underleaf-claude-{}", uuid().unwrap()));
        std::fs::create_dir_all(root.join("home")).unwrap();
        let program = Self::program(&root, "claude", mode, "2.1.358");
        let mut setup = Setup::fake(&root);
        setup.claude = vec![program];
        Self { setup, root }
    }

    fn program(root: &Path, name: &str, mode: &str, version: &str) -> PathBuf {
        let script = include_str!("../../../tests/fixtures/fake-claude.sh")
            .replace("@MODE@", mode)
            .replace("@RECORD@", root.to_str().unwrap())
            .replace("@VERSION@", version);
        script_at(&root.join(name), &script)
    }

    pub(in crate::ai) fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }

    pub(in crate::ai) fn argv(&self) -> Vec<String> {
        self.read("argv")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    }

    fn argument(&self, after: &str) -> String {
        let argv = self.argv();
        let at = argv.iter().position(|a| a == after).unwrap();
        argv[at + 1].clone()
    }

    /// The messages written to its input.
    pub(in crate::ai) fn received(&self) -> Vec<Value> {
        self.read("stdin")
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    async fn ask(&self) -> Result<Reply, Error> {
        let (_keep, cancel) = watch::channel(false);
        ask(
            &self.setup,
            &claude("haiku"),
            "Fixed instructions.",
            SECRET,
            cancel,
        )
        .await
    }
}

/// Writes a script that can be run.
pub(in crate::ai) fn script_at(path: &Path, script: &str) -> PathBuf {
    // Written by another process: a file this one holds open for writing may not be run.
    let mut writer = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    assert!(writer.wait().unwrap().success());
    path.to_owned()
}

/// Orphans are reaped by the system, which takes a moment.
pub(in crate::ai) async fn gone(pid: &str) -> bool {
    let pid: libc::pid_t = pid.trim().parse().unwrap();
    for _ in 0..200 {
        // SAFETY: signal 0 only asks whether the process exists.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        sleep(Duration::from_millis(20)).await;
    }
    false
}

pub(in crate::ai) async fn appears(fake: &Fake, name: &str) -> String {
    for _ in 0..500 {
        let found = fake.read(name);
        if found.ends_with('\n') {
            return found;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("{name} was never written");
}

#[tokio::test]
async fn runs_locked_down_with_the_text_only_on_stdin() {
    // Planted keys and providers must not reach the process.
    std::env::set_var("ANTHROPIC_API_KEY", "planted");
    std::env::set_var("ANTHROPIC_BASE_URL", "https://example.invalid");
    std::env::set_var("CLAUDE_CODE_USE_BEDROCK", "1");
    let fake = Fake::new("ok");
    // Another session's files stay.
    let other = fake.setup.home.join(".claude/projects/fake/other.jsonl");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, "kept").unwrap();

    let reply = fake.ask().await.unwrap();
    assert_eq!(reply.text, r#"{"issues":[]}"#);
    assert_eq!((reply.input_tokens, reply.output_tokens), (132, 7));
    assert_eq!(reply.model, "claude-test");

    let session = fake.argument("--session-id");
    assert_eq!(session.len(), 36);
    let expected = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--model",
        "haiku",
        "--session-id",
        &session,
        "--no-session-persistence",
        "--tools",
        "",
        "--restricted",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--disable-slash-commands",
        "--no-chrome",
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        "--system-prompt",
        "Fixed instructions.",
    ];
    assert_eq!(fake.argv(), expected);
    assert!(!fake.read("argv").contains("manuscript"));

    let env = fake.read("env");
    let allowed = [
        "HOME",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "LANG",
        "PATH",
        "CLAUDE_CODE_DISABLE_ATTACHMENTS",
        "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        // Set by the shell running the fake.
        "PWD",
        "OLDPWD",
        "SHLVL",
        "_",
    ];
    for line in env.lines() {
        let name = line.split('=').next().unwrap();
        assert!(allowed.contains(&name), "{name} was passed on");
    }
    assert!(env.contains("CLAUDE_CODE_DISABLE_ATTACHMENTS=1\n"));

    let cwd = PathBuf::from(fake.read("cwd").trim());
    assert!(cwd
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("ul-"));
    assert_eq!(fake.read("cwd-entries").trim(), "0");
    assert!(!cwd.exists(), "the directory is removed");

    let received = fake.received();
    let requests: Vec<_> = received
        .iter()
        .map(|m| m["request"]["subtype"].as_str().unwrap_or("user"))
        .collect();
    assert_eq!(
        requests,
        ["initialize", "get_usage", "get_context_usage", "user"]
    );
    assert!(received[0]["request"]["hooks"].is_null());
    assert_eq!(received[3]["message"]["content"], SECRET);

    let projects = fake.setup.home.join(".claude/projects/fake");
    assert!(!projects.join(&session).exists());
    assert!(!projects.join(format!("{session}.jsonl")).exists());
    assert!(other.exists());
}

#[tokio::test]
async fn skips_versions_without_the_locking_options() {
    let mut fake = Fake::new("ok");
    let old = Fake::program(&fake.root, "old", "ok", "2.1.357");
    let new = fake.setup.claude[0].clone();
    fake.setup.claude = vec![fake.root.join("missing"), old.clone(), new.clone()];
    let (found, version) = find(&fake.setup).await.unwrap();
    assert_eq!((found, version.as_str()), (new, "2.1.358"));

    fake.setup.claude = vec![old];
    assert_eq!(fake.ask().await.unwrap_err(), Error::Unavailable);
    assert_eq!(fake.read("starts"), "");
    let status = status(&fake.setup).await;
    assert!(!status.found);
    assert_eq!(
        status.problem.unwrap(),
        "Install or update Claude Code to use this."
    );
}

#[tokio::test]
async fn sends_no_text_unless_every_check_passes() {
    for (mode, expected) in [
        ("signed-out", Error::SignedOut),
        ("api-key", Error::ApiBilling),
        ("other-provider", Error::ApiBilling),
        ("extra-usage", Error::ExtraUsage),
        ("credits", Error::ExtraUsage),
        ("spend", Error::ExtraUsage),
        ("no-extra-field", Error::Failed),
        ("no-limits", Error::Failed),
        ("quota", Error::Quota(Some(981_173_106))),
        ("memory", Error::Failed),
        ("mcp", Error::Tools),
        ("malformed", Error::Failed),
        ("garbage", Error::Failed),
        ("control-request", Error::Failed),
    ] {
        let fake = Fake::new(mode);
        assert_eq!(fake.ask().await.unwrap_err(), expected, "{mode}");
        assert!(!fake.read("stdin").contains("manuscript"), "{mode}");
        assert!(
            fake.received().iter().all(|m| m["type"] != "user"),
            "{mode}"
        );
        assert_eq!(fake.read("starts"), "start\n", "{mode}: no retry");
    }
}

#[tokio::test]
async fn stops_on_anything_unexpected_during_a_turn() {
    for (mode, expected) in [
        ("init-tool", Error::Tools),
        ("plugin", Error::Tools),
        ("tool-use", Error::Tools),
        ("overage", Error::ExtraUsage),
        ("error", Error::Failed),
    ] {
        let fake = Fake::new(mode);
        let started = Instant::now();
        let error = fake.ask().await.unwrap_err();
        assert_eq!(error, expected, "{mode}");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "{mode}: killed"
        );
        assert!(
            !error.message(Provider::Claude).contains("manuscript"),
            "{mode}"
        );
        assert_eq!(fake.read("starts"), "start\n", "{mode}: no retry");
    }
}

#[tokio::test]
async fn cancel_and_timeout_kill_grandchildren() {
    let fake = Fake::new("hang");
    let (cancel, cancelled) = watch::channel(false);
    let setup = fake.setup.clone();
    let task =
        tokio::spawn(
            async move { ask(&setup, &claude("sonnet"), "Fixed.", SECRET, cancelled).await },
        );
    let grandchild = appears(&fake, "grandchild").await;
    cancel.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    assert!(gone(&grandchild).await);

    let mut fake = Fake::new("hang");
    fake.setup.turn_timeout = Duration::from_secs(3);
    assert_eq!(fake.ask().await.unwrap_err(), Error::Failed);
    assert!(gone(&appears(&fake, "grandchild").await).await);
}

#[tokio::test]
async fn status_reports_the_plan_and_sends_no_prompt() {
    let fake = Fake::new("ok");
    let report = status(&fake.setup).await;
    assert!(report.found && report.signed_in && report.problem.is_none());
    assert_eq!(report.plan.as_deref(), Some("max"));
    assert_eq!(report.five_hour.unwrap().used, 12.0);
    assert_eq!(report.seven_day.unwrap().used, 34.0);
    assert!(fake.received().iter().all(|m| m["type"] != "user"));
    let infos = crate::ai::providers::infos(&fake.setup).await;
    assert!(!serde_json::to_string(&infos)
        .unwrap()
        .contains("example.invalid"));
}

#[test]
fn reads_versions() {
    assert_eq!(version_number("2.1.358 (Claude Code)\n"), Some((2, 1, 358)));
    assert_eq!(version_number("2.1.358"), None);
    assert_eq!(version_number("2.1.358 (Other)"), None);
    assert!(version_number("10.0.0 (Claude Code)").unwrap() > MINIMUM);
}

#[tokio::test]
async fn offers_the_reported_models_and_efforts_and_nothing_else() {
    let fake = Fake::new("ok");
    let report = status(&fake.setup).await;
    let ids: Vec<&str> = report.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["sonnet", "opus", "haiku"], "no `default`");
    assert_eq!(report.models[0].efforts.len(), 5);
    assert!(report.models[2].efforts.is_empty());

    let mut choice = claude("opus");
    choice.effort = Some(Effort::High);
    let (_keep, cancel) = watch::channel(false);
    ask(&fake.setup, &choice, "Fixed.", SECRET, cancel)
        .await
        .unwrap();
    assert_eq!(fake.argument("--model"), "opus");
    assert_eq!(fake.argument("--effort"), "high");

    for (model, effort) in [
        ("fable", None),
        ("default", None),
        ("haiku", Some(Effort::Low)),
        ("--dangerously-skip-permissions", None),
    ] {
        let fake = Fake::new("ok");
        let choice = Choice {
            effort,
            ..claude(model)
        };
        let (_keep, cancel) = watch::channel(false);
        let refused = ask(&fake.setup, &choice, "Fixed.", SECRET, cancel).await;
        assert_eq!(refused.unwrap_err(), Error::Choice, "{model}");
        assert!(!fake.read("stdin").contains("manuscript"), "{model}");
    }
}
