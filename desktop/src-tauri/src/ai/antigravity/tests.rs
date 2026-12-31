use super::*;

use crate::ai::agent::tests::{appears, gone, script_at, Fake, SECRET};
use crate::ai::providers::{sign_in, sign_out};

fn fake(mode: &str) -> Fake {
    let mut fake = Fake::new("ok");
    let script = include_str!("../../../tests/fixtures/fake-agy.sh")
        .replace("@MODE@", mode)
        .replace("@RECORD@", fake.root.to_str().unwrap())
        .replace("@VERSION@", "1.6.6");
    fake.setup.antigravity = vec![script_at(&fake.root.join("agy"), &script)];
    fake
}

fn chosen(model: &str, effort: Option<Effort>) -> Choice {
    Choice {
        provider: Provider::Antigravity,
        model: model.into(),
        effort,
    }
}

fn gemini() -> Choice {
    chosen("gemini-4-test", Some(Effort::Low))
}

async fn ask_with(fake: &Fake, choice: &Choice) -> Result<Reply, Error> {
    let (_keep, cancel) = watch::channel(false);
    ask(&fake.setup, choice, "Fixed instructions.", SECRET, cancel).await
}

fn scratch(fake: &Fake) -> PathBuf {
    PathBuf::from(fake.read("cwd").trim())
}

#[tokio::test]
async fn runs_contained_without_tools_and_the_text_only_in_the_prompt() {
    std::env::set_var("GEMINI_API_KEY", "planted");
    let fake = fake("ok");
    let reply = ask_with(&fake, &gemini()).await.unwrap();
    assert_eq!(reply.text, r#"{"issues":[]}"#);
    assert_eq!((reply.input_tokens, reply.output_tokens), (132, 7));
    assert_eq!(reply.model, "gemini-4-test");

    let folder = scratch(&fake);
    assert!(!folder.exists(), "the scratch folder is removed");
    let gem = folder.join("gem");
    assert_eq!(
        fake.argv(),
        [
            "acp",
            "--gemini-dir",
            gem.to_str().unwrap(),
            "--include-default-customizations=false",
            "--disable-telemetry",
            "--log-file",
            folder.join("a.log").to_str().unwrap(),
            "--agent",
            "underleaf",
        ]
    );
    let env = fake.read("env");
    for line in [
        format!("HOME={}", fake.setup.home.display()),
        format!("GEMINI_HOME={}", gem.display()),
        format!("TMPDIR={}", folder.join("tmp").display()),
        "AGY_CLI_DISABLE_AUTO_UPDATE=true".into(),
        "SSH_CONNECTION=127.0.0.1 0 127.0.0.1 0".into(),
    ] {
        assert!(env.lines().any(|found| found == line), "{line}");
    }
    assert!(!env.contains("planted"));
    assert!(!fake.read("env-usage").contains("planted"));
    assert!(fake.read("env-usage").contains("SSH_CONNECTION="));

    let settings: Value = serde_json::from_str(&fake.read("settings")).unwrap();
    assert_eq!(
        settings,
        json!({
            "useG1Credits": false,
            "permissions": { "deny": [
                "command(*)", "read_file(*)", "write_file(*)", "read_url(*)", "mcp(*)",
            ] },
        })
    );
    assert_eq!(
        fake.read("agent"),
        "---\nname: underleaf\ndescription: Answers from the text it is given.\ntools: []\n\
         mainAgent: true\nsubagent: false\ninheritMcp: false\n---\n\n# Instructions\n\n\
         Fixed instructions.\n"
    );

    let messages = fake.received();
    let methods: Vec<_> = messages
        .iter()
        .map(|m| m["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        [
            "initialize",
            "authenticate",
            "session/new",
            "session/set_config_option",
            "session/set_config_option",
            "session/prompt",
        ]
    );
    assert_eq!(
        messages[0]["params"],
        json!({ "protocolVersion": 1, "clientCapabilities": {} })
    );
    assert_eq!(
        messages[1]["params"],
        json!({ "methodId": "oauth-personal" })
    );
    assert_eq!(
        messages[2]["params"],
        json!({ "cwd": folder.join("work"), "mcpServers": [] })
    );
    assert_eq!(messages[3]["params"]["configId"], "model");
    assert_eq!(messages[4]["params"]["value"], "low");
    assert_eq!(
        messages[5]["params"]["prompt"],
        json!([{ "type": "text", "text": SECRET }])
    );
    let before = serde_json::to_string(&messages[..5]).unwrap();
    assert!(!before.contains("manuscript"));
    assert!(!fake.read("agent").contains("manuscript"));
}

#[tokio::test]
async fn sends_no_text_unless_every_check_passes() {
    for (mode, expected) in [
        ("signed-out", Error::SignedOut),
        ("free-tier", Error::Plan),
        ("no-agent", Error::Tools),
        ("silent-log", Error::Tools),
        ("usage-fails", Error::Failed),
    ] {
        let fake = fake(mode);
        let error = ask_with(&fake, &gemini()).await.unwrap_err();
        assert_eq!(error, expected, "{mode}");
        assert!(!fake.read("stdin").contains("session/prompt"), "{mode}");
        assert!(!fake.read("stdin").contains("manuscript"), "{mode}");
    }
    let fake = fake("keeps-model");
    let error = ask_with(&fake, &chosen("claude-test-5", None))
        .await
        .unwrap_err();
    assert_eq!(error, Error::Rerouted);
    assert!(!fake.read("stdin").contains("session/prompt"));

    for (model, effort) in [
        ("llama-1", None),
        ("gemini-unknown", None),
        ("gemini-orchestrator", None),
        ("gemini-4-test", Some(Effort::Max)),
    ] {
        let fake = self::fake("ok");
        let error = ask_with(&fake, &chosen(model, effort)).await.unwrap_err();
        assert_eq!(error, Error::Choice, "{model}");
        assert!(!fake.read("stdin").contains("session/prompt"), "{model}");
    }
}

#[tokio::test]
async fn needs_quota_left_in_the_models_group() {
    let row = |group: &str, label: &str, left: &str| {
        format!("{group}\t{label}\t{left}\t2027-01-04T12:00:00Z\n")
    };
    let g = "Gemini Models";
    for (rows, allowed) in [
        (row(g, WEEKLY, "0%") + &row(g, FIVE_HOURS, "50%"), false),
        (row(g, WEEKLY, "50%") + &row(g, FIVE_HOURS, "0%"), false),
        (row(g, WEEKLY, "50%"), false),
        (row(g, FIVE_HOURS, "50%"), false),
        (
            row(g, WEEKLY, "disabled") + &row(g, FIVE_HOURS, "5%"),
            false,
        ),
        (row(g, WEEKLY, "some") + &row(g, FIVE_HOURS, "5%"), false),
        ("Something else entirely\n".into(), false),
        (row(g, WEEKLY, "1%") + &row(g, FIVE_HOURS, "disabled"), true),
        (row(g, WEEKLY, "1%") + &row(g, FIVE_HOURS, "1%"), true),
    ] {
        let fake = fake("ok");
        std::fs::write(fake.root.join("usage"), &rows).unwrap();
        let asked = ask_with(&fake, &gemini()).await;
        assert_eq!(asked.is_ok(), allowed, "{rows}");
        if !allowed {
            assert!(
                matches!(asked.unwrap_err(), Error::Quota(_) | Error::Failed),
                "{rows}"
            );
            assert_eq!(fake.read("starts"), "", "nothing started: {rows}");
        }
    }
    assert_eq!(group("claude-x"), group("gpt-x"));
    assert_eq!(group("llama-x"), None);
}

#[tokio::test]
async fn any_tool_call_or_request_stops_it() {
    for (mode, expected) in [
        ("tool-call", Error::Tools),
        ("plan", Error::Tools),
        ("request", Error::Tools),
        ("model-changes", Error::Rerouted),
        ("refusal", Error::Failed),
    ] {
        let fake = fake(mode);
        let started = tokio::time::Instant::now();
        let error = ask_with(&fake, &gemini()).await.unwrap_err();
        assert_eq!(error, expected, "{mode}");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "{mode}: killed"
        );
        assert!(gone(&fake.read("pid")).await, "{mode}");
        assert!(!scratch(&fake).exists(), "{mode}");
    }
}

#[tokio::test]
async fn cancel_and_timeout_kill_the_group() {
    let hanging = fake("hang");
    let (cancel, cancelled) = watch::channel(false);
    let setup = hanging.setup.clone();
    let task =
        tokio::spawn(async move { ask(&setup, &gemini(), "Fixed.", SECRET, cancelled).await });
    let grandchild = appears(&hanging, "grandchild").await;
    cancel.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), Error::Stopped);
    assert!(gone(&grandchild).await);
    assert!(!scratch(&hanging).exists());

    let mut slow = fake("hang");
    slow.setup.turn_timeout = Duration::from_secs(3);
    assert_eq!(ask_with(&slow, &gemini()).await.unwrap_err(), Error::Failed);
    assert!(gone(&appears(&slow, "grandchild").await).await);
}

#[tokio::test]
async fn status_groups_models_by_effort_and_reports_quota() {
    let fake = fake("ok");
    let report = info(&fake.setup).await;
    assert!(report.installed && report.signed_in && !report.chat);
    assert_eq!(report.problem, None);
    assert_eq!(report.plan.as_deref(), Some("Test plan"));
    let models: Vec<_> = report
        .models
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str(), m.efforts.as_slice()))
        .collect();
    assert_eq!(
        models,
        [
            (
                "gemini-4-test",
                "Gemini Test",
                &[Effort::Low, Effort::High][..]
            ),
            ("claude-test-5", "Claude Test", &[Effort::Medium][..]),
            ("llama-1", "Llama", &[Effort::Low][..]),
        ],
        "the multi-agent entry has no efforts"
    );
    assert!(report.models[0].problem.is_none() && report.models[2].problem.is_some());
    assert_eq!(report.limits[0].label, "Gemini: weekly limit");
    assert_eq!(report.limits[0].window.used, 60.0);
    assert_eq!(report.limits.len(), 3, "a limit that is off is left out");
    assert!(!fake.read("stdin").contains("session/prompt"));

    let mut used = String::new();
    for group in ["Gemini Models", "Claude and GPT models"] {
        for label in [WEEKLY, FIVE_HOURS] {
            used.push_str(&format!("{group}\t{label}\t0%\t\n"));
        }
    }
    std::fs::write(fake.root.join("usage"), used).unwrap();
    let report = info(&fake.setup).await;
    assert!(report
        .problem
        .unwrap()
        .starts_with("Antigravity limit reached."));
    assert!(report.models.iter().all(|m| m.problem.is_some()));
}

#[tokio::test]
async fn signs_in_and_out_with_its_own_command() {
    let fake = fake("ok");
    let (_keep, mut cancel) = watch::channel(false);
    sign_in(&fake.setup, Provider::Antigravity, &mut cancel)
        .await
        .unwrap();
    assert!(!fake.read("auth-env").contains("SSH_CONNECTION"));
    sign_out(&fake.setup, Provider::Antigravity).await.unwrap();
    assert_eq!(fake.read("auth"), "login logout ");

    // And Claude Code, which has its own options.
    sign_in(&fake.setup, Provider::Claude, &mut cancel)
        .await
        .unwrap();
    sign_out(&fake.setup, Provider::Claude).await.unwrap();
    assert!(fake
        .read("auth")
        .ends_with("auth login --claudeai auth logout "));

    let failing = self::fake("login-fails");
    let error = sign_in(&failing.setup, Provider::Antigravity, &mut cancel)
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "Sign-in did not finish. You can run `agy login` in Terminal instead."
    );

    let mut hanging = self::fake("login-hang");
    hanging.setup.login_timeout = Duration::from_secs(8);
    let error = sign_in(&hanging.setup, Provider::Antigravity, &mut cancel)
        .await
        .unwrap_err();
    assert!(error.starts_with("Sign-in did not finish."));
    assert!(gone(&appears(&hanging, "grandchild").await).await);

    let hanging = self::fake("login-hang");
    let (stop, mut stopped) = watch::channel(false);
    let setup = hanging.setup.clone();
    let task =
        tokio::spawn(async move { sign_in(&setup, Provider::Antigravity, &mut stopped).await });
    let grandchild = appears(&hanging, "grandchild").await;
    stop.send(true).unwrap();
    assert_eq!(task.await.unwrap().unwrap_err(), "Stopped.");
    assert!(gone(&grandchild).await);
}
