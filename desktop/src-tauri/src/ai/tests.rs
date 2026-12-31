use super::*;

use super::agent::tests::{appears, claude, gone, Fake, SECRET};
use super::providers::Effort;

fn prepared(desk: &Mutex<Desk>, root: &str) -> Preview {
    let epoch = lock(desk).epoch;
    prepare(
        desk,
        epoch,
        root.into(),
        &Visible::of("main.tex", SECRET),
        claude("opus"),
    )
    .unwrap()
}

fn root() -> Option<PathBuf> {
    Some("/paper".into())
}

#[tokio::test]
async fn sends_exactly_what_was_shown_and_only_once() {
    let fake = Fake::new("ok");
    let desk = Mutex::new(Desk::default());
    let preview = prepared(&desk, "/paper");
    assert!(preview.input.contains("Synthetic manuscript sentence"));
    assert_eq!(
        preview.estimated_tokens,
        (preview.instructions.chars().count() + preview.input.chars().count()) / 4
    );
    assert_eq!(fake.read("starts"), "", "preparing runs nothing");

    let answer = send(&desk, &fake.setup, root(), &preview.id, &preview.choice)
        .await
        .unwrap();
    assert_eq!((answer.suggestions.len(), answer.discarded), (0, 0));
    assert_eq!(fake.received()[3]["message"]["content"], preview.input);
    let argv = fake.argv();
    assert_eq!(argv.last().unwrap(), preview.instructions);
    assert!(argv.iter().any(|a| a == "opus"));

    let again = send(&desk, &fake.setup, root(), &preview.id, &preview.choice).await;
    assert_eq!(again.unwrap_err(), STALE);
    assert_eq!(fake.read("starts"), "start\n");
}

#[tokio::test]
async fn refuses_after_a_change_of_selection_or_project() {
    let fake = Fake::new("ok");
    let desk = Mutex::new(Desk::default());

    let preview = prepared(&desk, "/paper");
    lock(&desk).clear();
    let sent = send(&desk, &fake.setup, root(), &preview.id, &preview.choice).await;
    assert_eq!(sent.unwrap_err(), STALE);

    let preview = prepared(&desk, "/paper");
    for other in [Some("/other".into()), None] {
        let sent = send(&desk, &fake.setup, other, &preview.id, &preview.choice).await;
        assert_eq!(sent.unwrap_err(), STALE);
    }

    // Built from the old selection, finished after it changed.
    let epoch = lock(&desk).epoch;
    lock(&desk).clear();
    let late = prepare(
        &desk,
        epoch,
        "/paper".into(),
        &Visible::of("main.tex", SECRET),
        claude("sonnet"),
    );
    assert_eq!(late.unwrap_err(), STALE);
    assert!(lock(&desk).pending.is_none());
    assert_eq!(fake.read("starts"), "");
}

#[tokio::test]
async fn a_changed_choice_discards_what_was_shown() {
    let fake = Fake::new("ok");
    let desk = Mutex::new(Desk::default());
    let mut other = claude("opus");
    other.effort = Some(Effort::Low);
    for choice in [claude("sonnet"), other] {
        let preview = prepared(&desk, "/paper");
        let sent = send(&desk, &fake.setup, root(), &preview.id, &choice).await;
        assert_eq!(sent.unwrap_err(), STALE);
        assert!(lock(&desk).pending.is_none());
        let again = send(&desk, &fake.setup, root(), &preview.id, &preview.choice).await;
        assert_eq!(again.unwrap_err(), STALE);
    }
    assert_eq!(fake.read("starts"), "", "nothing ran");
}

#[tokio::test]
async fn one_request_runs_at_a_time_and_a_change_stops_it() {
    let fake = Fake::new("hang");
    let desk = std::sync::Arc::new(Mutex::new(Desk::default()));
    let preview = prepared(&desk, "/paper");
    let (shared, setup) = (desk.clone(), fake.setup.clone());
    let task =
        tokio::spawn(
            async move { send(&shared, &setup, root(), &preview.id, &preview.choice).await },
        );
    let grandchild = appears(&fake, "grandchild").await;

    let second = prepared(&desk, "/paper");
    let sent = send(&desk, &fake.setup, root(), &second.id, &second.choice).await;
    assert_eq!(sent.unwrap_err(), "A request is already running.");

    lock(&desk).clear();
    assert_eq!(task.await.unwrap().unwrap_err(), "Stopped.");
    assert!(gone(&grandchild).await);
    assert!(lock(&desk).running.is_none());
}

#[tokio::test]
async fn errors_hold_no_manuscript_text() {
    for mode in ["error", "signed-out", "init-tool"] {
        let fake = Fake::new(mode);
        let desk = Mutex::new(Desk::default());
        let preview = prepared(&desk, "/paper");
        let error = send(&desk, &fake.setup, root(), &preview.id, &preview.choice)
            .await
            .unwrap_err();
        assert!(!error.contains("manuscript"), "{error}");
    }
    let fake = Fake::new("ok");
    std::fs::write(
        fake.root.join("reply"),
        "{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\
         \"delta\":{\"type\":\"text_delta\",\"text\":\"Synthetic manuscript sentence\"}}}\n",
    )
    .unwrap();
    let desk = Mutex::new(Desk::default());
    let preview = prepared(&desk, "/paper");
    let error = send(&desk, &fake.setup, root(), &preview.id, &preview.choice)
        .await
        .unwrap_err();
    assert_eq!(error, "The reply could not be read.");
    assert_eq!(fake.read("starts"), "start\n", "not asked again");
}

#[test]
fn refuses_more_text_than_one_check_takes() {
    let long = "Three plain words. ".repeat(2_500);
    let error = grammar::prepare(&Visible::of("main.tex", &long));
    assert!(error.err().unwrap().contains("fewer sections"));
    let error = grammar::prepare(&Visible::of("main.tex", "Two words"));
    assert_eq!(error.err().unwrap(), "Choose a section with text to check.");
}
