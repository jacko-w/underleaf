use super::*;

use std::fs::File;

use crate::ai::agent::tests::{appears, gone, script_at, Fake, SECRET};
use crate::ai::process::registered;
use crate::ai::providers;

/// A fake Codex, with a sign-in file it must never open and a program that opens links.
pub(in crate::ai) fn install(fake: &mut Fake, mode: &str) {
    let script = include_str!("../../../tests/fixtures/fake-codex.sh")
        .replace("@MODE@", mode)
        .replace("@RECORD@", fake.root.to_str().unwrap())
        .replace("@VERSION@", "0.179.0");
    fake.setup.codex = vec![script_at(&fake.root.join("codex"), &script)];
    std::fs::create_dir_all(fake.setup.home.join(".codex")).unwrap();
    std::fs::write(fake.setup.home.join(".codex/auth.json"), "{}").unwrap();
    let opener = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >>'{}/opened'\n",
        fake.root.display()
    );
    script_at(&fake.setup.opener, &opener);
}

fn fake(mode: &str) -> Fake {
    let mut fake = Fake::new("ok");
    install(&mut fake, mode);
    fake
}

pub(in crate::ai) fn codex(effort: Option<Effort>) -> Choice {
    Choice {
        provider: Provider::Codex,
        model: "gpt-test".into(),
        effort,
    }
}

async fn ask_with(fake: &Fake, choice: &Choice) -> Result<Reply, Error> {
    let (_keep, cancel) = watch::channel(false);
    ask(&fake.setup, choice, "Fixed instructions.", SECRET, cancel).await
}

/// The messages written to the sandboxed or the plain process.
fn sent(fake: &Fake, kind: &str) -> Vec<Value> {
    fake.read(&format!("stdin-{kind}"))
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn methods(messages: &[Value]) -> Vec<&str> {
    messages
        .iter()
        .filter_map(|m| m["method"].as_str())
        .collect()
}

fn scratch(fake: &Fake) -> PathBuf {
    PathBuf::from(fake.read("cwd").trim())
}

#[tokio::test]
async fn runs_isolated_with_the_text_only_on_stdin() {
    std::env::set_var("OPENAI_API_KEY", "planted");
    let fake = fake("ok");
    let reply = ask_with(&fake, &codex(Some(Effort::Low))).await.unwrap();
    assert_eq!(reply.text, r#"{"issues":[]}"#);
    assert_eq!((reply.input_tokens, reply.output_tokens), (132, 7));
    assert_eq!(reply.model, "gpt-test");

    assert_eq!(fake.read("argv-contained"), "app-server\0");
    assert_eq!(fake.read("starts"), "contained\n", "nothing outside it");

    let folder = scratch(&fake);
    assert!(!folder.exists(), "the scratch folder is removed");
    let home = folder.join("home");
    let env = fake.read("env-contained");
    let allowed = [
        "HOME",
        "CODEX_HOME",
        "TMPDIR",
        "USER",
        "LOGNAME",
        "LANG",
        "PATH",
        "SSL_CERT_FILE",
        "CODEX_REFRESH_TOKEN_URL_OVERRIDE",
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
    for line in [
        format!("HOME={}", home.display()),
        format!("CODEX_HOME={}", home.display()),
        format!("TMPDIR={}", folder.join("tmp").display()),
        "SSL_CERT_FILE=/etc/ssl/cert.pem".into(),
        "CODEX_REFRESH_TOKEN_URL_OVERRIDE=http://127.0.0.1:9/".into(),
    ] {
        assert!(env.lines().any(|found| found == line), "{line}");
    }
    assert_eq!(fake.read("home-entries"), "auth.json\n");
    let auth = fake.setup.home.join(".codex/auth.json");
    assert_eq!(
        fake.read("link").trim(),
        auth.canonicalize().unwrap().to_str().unwrap()
    );

    let messages = sent(&fake, "contained");
    assert_eq!(
        methods(&messages),
        [
            "initialize",
            "initialized",
            "account/read",
            "account/rateLimits/read",
            "model/list",
            "model/list",
            "thread/start",
            "turn/start",
        ]
    );
    assert_eq!(
        messages[0]["params"]["capabilities"],
        json!({ "experimentalApi": true, "requestAttestation": false })
    );
    assert_eq!(
        messages[6]["params"],
        json!({
            "model": "gpt-test",
            "ephemeral": true,
            "cwd": folder.join("work"),
            "approvalPolicy": "never",
            "sandbox": "read-only",
            "allowProviderModelFallback": false,
            "isolatedDynamicTools": true,
            "environments": [],
            "baseInstructions": "Fixed instructions.",
            "developerInstructions": DEVELOPER,
            "dynamicTools": [],
        })
    );
    assert_eq!(
        messages[7]["params"],
        json!({
            "threadId": "thread-1",
            "effort": "low",
            "input": [{ "type": "text", "text": SECRET, "text_elements": [] }],
        })
    );
    let before = serde_json::to_string(&messages[..7]).unwrap();
    assert!(!before.contains("manuscript"));
}

#[tokio::test]
async fn sends_no_text_unless_every_check_passes() {
    for (mode, expected) in [
        ("signed-out", Error::SignedOut),
        ("api-key", Error::ApiBilling),
        ("unknown-plan", Error::Plan),
        ("hc-plan", Error::Plan),
        ("usage-based", Error::Plan),
        ("automation", Error::Plan),
        ("credits", Error::Credits),
        ("unlimited", Error::Credits),
        ("balance", Error::Credits),
        ("no-credits-field", Error::Credits),
        ("second-bucket", Error::Credits),
        ("not-allowed", Error::Credits),
        ("spend", Error::Quota(None)),
        ("quota", Error::Quota(Some(981_173_106))),
        ("asks", Error::Tools),
        ("never-reads", Error::Failed),
        ("not-isolated", Error::Tools),
        ("no-isolated", Error::Tools),
        ("wrong-model", Error::Rerouted),
        ("sources", Error::Failed),
        ("kept", Error::Failed),
        ("other-provider", Error::Failed),
    ] {
        let fake = fake(mode);
        let error = ask_with(&fake, &codex(None)).await.unwrap_err();
        assert_eq!(error, expected, "{mode}");
        assert!(
            !fake.read("stdin-contained").contains("manuscript"),
            "{mode}"
        );
        assert!(!methods(&sent(&fake, "contained")).contains(&"turn/start"));
        assert!(!scratch(&fake).exists(), "{mode}");
        assert!(!error.message(Provider::Codex).contains("manuscript"));
    }
}

#[tokio::test]
async fn refuses_a_model_or_effort_it_does_not_report() {
    for (model, effort) in [
        ("gpt-secret", None),
        ("gpt-unknown", None),
        ("gpt-second", Some(Effort::High)),
        ("--flag", None),
    ] {
        let fake = fake("ok");
        let choice = Choice {
            model: model.into(),
            ..codex(effort)
        };
        let error = ask_with(&fake, &choice).await.unwrap_err();
        assert_eq!(error, Error::Choice, "{model}");
        assert!(!fake.read("stdin-contained").contains("thread/start"));
    }
}

#[tokio::test]
async fn needs_a_sign_in_file_and_a_native_program_new_enough() {
    let signed_out = fake("ok");
    std::fs::remove_file(signed_out.setup.home.join(".codex/auth.json")).unwrap();
    let error = ask_with(&signed_out, &codex(None)).await.unwrap_err();
    assert_eq!(error, Error::SignedOut);
    assert_eq!(signed_out.read("starts"), "", "nothing ran");

    let mut old = fake("ok");
    let script = include_str!("../../../tests/fixtures/fake-codex.sh")
        .replace("@VERSION@", "0.178.9")
        .replace("@RECORD@", old.root.to_str().unwrap());
    old.setup.codex = vec![script_at(&old.root.join("old"), &script)];
    let error = ask_with(&old, &codex(None)).await.unwrap_err();
    assert_eq!(error, Error::Unavailable);

    // Without the tests' allowance, a script such as npm's is not run.
    old.setup.uncontained = false;
    let found = providers::find_native(&old.setup, &old.setup.codex, MINIMUM, version_number).await;
    assert_eq!(found.unwrap_err(), Error::NotNative);
    assert_eq!(
        Error::NotNative.message(Provider::Codex),
        "Install the native Codex CLI."
    );
    assert_eq!(old.read("starts"), "");
}

fn age(fake: &Fake, days: u64) {
    let auth = fake.setup.home.join(".codex/auth.json");
    let file = File::options().write(true).open(auth).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60))
        .unwrap();
}

#[tokio::test]
async fn renews_an_old_or_unreadable_sign_in_outside_the_sandbox_once() {
    let fresh = fake("ok");
    age(&fresh, 6);
    ask_with(&fresh, &codex(None)).await.unwrap();
    assert_eq!(fresh.read("starts"), "contained\n");

    let old = fake("ok");
    age(&old, 8);
    ask_with(&old, &codex(None)).await.unwrap();
    assert_eq!(old.read("starts"), "plain\ncontained\n");
    let plain = sent(&old, "plain");
    assert_eq!(
        methods(&plain),
        ["initialize", "initialized", "account/read"]
    );
    assert_eq!(plain[2]["params"], json!({ "refreshToken": true }));
    assert!(!old.read("stdin-plain").contains("manuscript"));
    assert!(!old.read("env-plain").contains("CODEX_"));

    let unreadable = fake("read-fails");
    ask_with(&unreadable, &codex(None)).await.unwrap();
    assert_eq!(unreadable.read("starts"), "contained\nplain\ncontained\n");

    let broken = fake("never-reads");
    let error = ask_with(&broken, &codex(None)).await.unwrap_err();
    assert_eq!(error, Error::Failed);
    assert_eq!(broken.read("starts"), "contained\nplain\ncontained\n");
}

#[tokio::test]
async fn stops_on_anything_unexpected_during_a_turn() {
    for (mode, expected) in [
        ("command-item", Error::Tools),
        ("web-item", Error::Tools),
        ("approval", Error::Tools),
        ("tool-call", Error::Tools),
        ("tool-item", Error::Tools),
        ("other-thread", Error::Tools),
        ("rerouted", Error::Rerouted),
        ("credits-later", Error::Credits),
        ("used-up", Error::Quota(None)),
        ("failed", Error::Failed),
    ] {
        let fake = fake(mode);
        let started = Instant::now();
        let error = ask_with(&fake, &codex(None)).await.unwrap_err();
        assert_eq!(error, expected, "{mode}");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "{mode}: killed"
        );
        assert!(gone(&fake.read("pid")).await, "{mode}");
        assert!(!scratch(&fake).exists(), "{mode}");
        assert!(!error.message(Provider::Codex).contains("manuscript"));
    }
}

#[tokio::test]
async fn cancel_interrupts_then_kills_and_a_timeout_kills() {
    let hanging = fake("hang");
    let (cancel, cancelled) = watch::channel(false);
    let setup = hanging.setup.clone();
    let task =
        tokio::spawn(async move { ask(&setup, &codex(None), "Fixed.", SECRET, cancelled).await });
    let grandchild = appears(&hanging, "grandchild").await;
    // What quitting the app would kill and remove.
    let pid = hanging.read("pid").trim().parse().unwrap();
    assert_eq!(registered(pid), Some(scratch(&hanging)));
    cancel.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    assert!(gone(&grandchild).await);
    assert!(!scratch(&hanging).exists());
    assert_eq!(registered(pid), None);

    let mut slow = fake("hang");
    slow.setup.turn_timeout = Duration::from_secs(3);
    let error = ask_with(&slow, &codex(None)).await.unwrap_err();
    assert_eq!(error, Error::Failed);
    assert!(gone(&appears(&slow, "grandchild").await).await);

    // A turn that obeys is interrupted before it is killed.
    let polite = fake("ok");
    std::fs::write(polite.root.join("interruptible"), "").unwrap();
    let (cancel, cancelled) = watch::channel(false);
    let setup = polite.setup.clone();
    let task =
        tokio::spawn(async move { ask(&setup, &codex(None), "Fixed.", SECRET, cancelled).await });
    appears(&polite, "waiting").await;
    cancel.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    let last = sent(&polite, "contained").pop().unwrap();
    assert_eq!(last["method"], "turn/interrupt");
    assert_eq!(
        last["params"],
        json!({ "threadId": "thread-1", "turnId": "turn-1" })
    );
}

#[tokio::test]
async fn status_lists_what_it_reports_without_starting_a_thread() {
    let fake = fake("ok");
    let report = info(&fake.setup).await;
    assert!(report.installed && report.signed_in && report.chat);
    assert_eq!(report.problem, None);
    assert_eq!(report.version.as_deref(), Some("0.179.0"));
    assert_eq!(report.plan.as_deref(), Some("pro"));
    let limits: Vec<_> = report
        .limits
        .iter()
        .map(|l| (l.label.as_str(), l.window.used))
        .collect();
    assert_eq!(limits, [("5-hour limit", 12.0), ("Weekly limit", 34.0)]);
    let models: Vec<&str> = report.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(models, ["gpt-test", "gpt-second"], "hidden ones left out");
    assert_eq!(
        report.models[0].efforts,
        [Effort::Low, Effort::Medium, Effort::High],
        "no ultra or persistent"
    );
    assert!(!fake.read("stdin-contained").contains("thread/start"));
    let shown = serde_json::to_string(&report).unwrap();
    assert!(!shown.contains("example.invalid"));

    let full = info(&self::fake("quota").setup).await;
    assert!(full.problem.unwrap().starts_with("Codex limit reached."));
    assert_eq!(full.models.len(), 2, "still listed");
}

#[tokio::test]
async fn signs_in_through_the_browser_and_out() {
    let fake = fake("ok");
    let (_keep, mut cancel) = watch::channel(false);
    sign_in(&fake.setup, &mut cancel).await.unwrap();
    assert_eq!(
        fake.read("opened"),
        "https://sign-in.example.invalid/start\n"
    );
    let messages = sent(&fake, "plain");
    assert_eq!(messages[2]["method"], "account/login/start");
    assert_eq!(messages[2]["params"], json!({ "type": "chatgpt" }));
    assert!(!methods(&messages).contains(&"account/login/cancel"));
    sign_out(&fake.setup).await.unwrap();
    assert_eq!(
        methods(&sent(&fake, "plain")).last(),
        Some(&"account/logout")
    );
    assert!(!fake.read("stdin-plain").contains("thread/"));
}

#[tokio::test]
async fn a_sign_in_that_does_not_finish_is_cancelled() {
    for (mode, opened) in [
        ("plain-link", false),
        ("wrong-login", true),
        ("login-hang", true),
        ("login-fails", true),
    ] {
        let mut fake = fake(mode);
        fake.setup.login_timeout = Duration::from_secs(8);
        let (_keep, mut cancel) = watch::channel(false);
        let error = sign_in(&fake.setup, &mut cancel).await.unwrap_err();
        assert_eq!(error, Error::Failed, "{mode}");
        assert_eq!(!fake.read("opened").is_empty(), opened, "{mode}");
        let cancelled = sent(&fake, "plain").pop().unwrap();
        assert_eq!(cancelled["method"], "account/login/cancel", "{mode}");
        assert_eq!(cancelled["params"], json!({ "loginId": "login-1" }));
    }

    let fake = fake("login-hang");
    let (cancel, mut cancelled) = watch::channel(false);
    let setup = fake.setup.clone();
    let task = tokio::spawn(async move { sign_in(&setup, &mut cancelled).await });
    appears(&fake, "opened").await;
    cancel.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    assert!(fake.read("stdin-plain").contains("account/login/cancel"));
}
