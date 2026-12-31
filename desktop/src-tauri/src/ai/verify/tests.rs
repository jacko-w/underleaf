use super::*;

use std::sync::Mutex;

use serde_json::json;

use crate::ai::agent::tests::{claude, Fake};
use crate::ai::results::tests::{cell, link, Paper};
use crate::ai::scope::Guard;
use crate::ai::{keep, lock, send, Desk, Kind};
use crate::visibility::select_titles;

/// A synthetic paper with the sections `titles` given to AI.
async fn paper(body: &str, titles: &[&str]) -> Paper {
    let main =
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let paper = Paper::new(&main);
    let sources = &paper.sources;
    select_titles(&sources.history, &sources.project, "main.tex", titles).await;
    paper
}

fn context(paper: &Paper) -> chat::Context {
    let project = paper.sources.project.clone();
    chat::Context {
        history: paper.sources.history.clone(),
        guard: Guard::new(project.root(), &paper.root.join("data")),
        project,
        main: "main.tex".into(),
        review: None,
    }
}

/// Saves a link for one region of `r.csv` and returns its id.
async fn linked(paper: &Paper, region: &str, units: &str) -> String {
    let mut new = link("r.csv", cell("v", region));
    new.units = units.into();
    results::save(&paper.sources, new).await.unwrap();
    results::load(&paper.sources.history)
        .unwrap()
        .last()
        .unwrap()
        .id
        .clone()
}

async fn check(paper: &Paper, attachments: &[Attachment]) -> Check {
    let all: Vec<String> = std::fs::read_to_string(paper.sources.history.join("visibility.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v["ai"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|s| s["id"].as_str().map(str::to_owned))
        .collect();
    let ncks = paper.sources.ncks.clone();
    request(&context(paper), &all, attachments, ncks, true)
        .await
        .unwrap()
}

fn claim(quote: &str, number: &str, link: &str, units: &str) -> Value {
    json!({ "quote": quote, "number": number, "link": (!link.is_empty()).then_some(link),
        "units": units, "wording_depends": false, "why": "w" })
}

async fn review(paper: &Paper, claims: &[Value]) -> (Report, Option<Checked>) {
    let reply = json!({ "claims": claims, "findings": [] }).to_string();
    check(paper, &[]).await.review(&reply).await.unwrap()
}

fn only(report: &Report) -> &Claim {
    assert_eq!(report.claims.len(), 1, "{:?}", report.claims);
    &report.claims[0]
}

fn reply_event(fake: &Fake, text: &str) {
    let event = json!({ "type": "stream_event", "event": { "type": "content_block_delta",
        "delta": { "type": "text_delta", "text": text } } });
    std::fs::write(fake.root.join("reply"), format!("{event}\n")).unwrap();
}

#[tokio::test]
async fn one_locked_down_turn_then_applies_what_was_ticked() {
    let paper = paper(
        "\\section{Results}\n𝛼 Warming in the north\nreached 3.2~K overall.\n\n\
         \\section{Notes}\nHidden words and 99.9 here, see \\label{fig:hidden}.\n",
        &["Results"],
    )
    .await;
    paper.write("r.csv", "region,v\nnorth,4.625\n");
    let mut new = link("r.csv", cell("v", "north"));
    new.figure = Some("fig:hidden".into());
    results::save(&paper.sources, new).await.unwrap();

    let fake = Fake::new("ok");
    reply_event(
        &fake,
        &json!({ "claims": [claim("north reached 3.2~K", "3.2", "r1", "K")], "findings": [] })
            .to_string(),
    );
    let desk = Mutex::new(Desk::default());
    let check = check(&paper, &[]).await;
    let request = (INSTRUCTIONS, check.input().to_owned(), check.withheld());
    let root = paper.sources.project.root().to_path_buf();
    let epoch = lock(&desk).epoch;
    let kind = Kind::Verify(Box::new(check));
    let preview = keep(&desk, epoch, root.clone(), kind, claude("haiku"), request).unwrap();

    assert!(preview.input.contains("reached 3.2~K"));
    assert!(preview.input.contains("[REDACTED]"));
    assert!(preview.input.contains("Sample result"));
    for hidden in ["Hidden words", "99.9", "4.625", "fig:hidden", "r.csv"] {
        assert!(!preview.input.contains(hidden), "{hidden}");
    }

    let answer = send(&desk, &fake.setup, Some(root), &preview.id, &preview.choice)
        .await
        .unwrap();
    assert_eq!(fake.received()[3]["message"]["content"], preview.input);
    assert_eq!(fake.read("starts"), "start\n");
    let argv = fake.argv();
    let after = |name: &str| argv[argv.iter().position(|a| a == name).unwrap() + 1].clone();
    assert_eq!(after("--tools"), "");
    assert_eq!(after("--mcp-config"), r#"{"mcpServers":{}}"#);
    assert!(!argv
        .iter()
        .any(|a| a == "--allowedTools" || a == "--json-schema"));

    let report = answer.report.unwrap();
    assert_eq!((report.checked, report.total), (1, 2));
    let found = only(&report);
    assert_eq!(found.status, Status::Outdated);
    assert_eq!(found.replacement.as_deref(), Some("4.6"));
    assert_eq!(found.section.as_deref(), Some("Results"));
    assert_eq!(
        (found.before.as_str(), found.after.as_str()),
        ("north\nreached ", "~K")
    );

    let checked = lock(&desk).checked.clone().unwrap();
    let id = found.id;
    let edits = checked.edits(&[id, id], &paper.sources).await.unwrap();
    let text = std::fs::read_to_string(paper.root.join("project/main.tex")).unwrap();
    let units: Vec<u16> = text.encode_utf16().collect();
    assert_eq!(edits.len(), 1);
    let edit = &edits[0];
    assert_eq!(
        (edit.expected.as_str(), edit.insert.as_str()),
        ("3.2", "4.6")
    );
    assert_eq!(
        String::from_utf16(&units[edit.from..edit.to]).unwrap(),
        "3.2"
    );

    lock(&desk).clear();
    assert!(lock(&desk).checked.is_none());
}

#[tokio::test]
async fn any_change_since_the_check_rejects_the_whole_apply() {
    let body = "\\section{Results}\nThe north rose by 1.0~K and the south by 2.0~K.\n";
    let paper = paper(body, &["Results"]).await;
    let csv = "region,v\nnorth,5\nsouth,6\n";
    paper.write("r.csv", csv);
    let north = linked(&paper, "north", "K").await;
    let south = linked(&paper, "south", "K").await;
    let (report, checked) = review(
        &paper,
        &[
            claim("north rose by 1.0~K", "1.0", &north, "K"),
            claim("south by 2.0~K", "2.0", &south, "K"),
        ],
    )
    .await;
    let checked = checked.unwrap();
    let ids: Vec<u64> = report.claims.iter().map(|c| c.id).collect();
    assert_eq!(checked.edits(&ids, &paper.sources).await.unwrap().len(), 2);

    paper.write("r.csv", "region,v\nnorth,5\nsouth,7\n");
    let error = checked.edits(&ids, &paper.sources).await.unwrap_err();
    assert!(error.contains("results changed"), "{error}");
    assert!(error.contains("Nothing was changed"));
    assert!(!error.contains("rose"), "no manuscript text: {error}");
    paper.write("r.csv", csv);

    let main = paper.root.join("project/main.tex");
    let text = std::fs::read_to_string(&main).unwrap();
    std::fs::write(&main, text.replace("south by", "south, by")).unwrap();
    let error = checked.edits(&ids, &paper.sources).await.unwrap_err();
    assert!(error.contains("text changed"), "{error}");
    std::fs::write(&main, &text).unwrap();

    assert!(checked
        .edits(&[ids[0] + 1000], &paper.sources)
        .await
        .is_err());
    assert!(checked.edits(&[], &paper.sources).await.is_err());
    // Hidden again since the check.
    let sources = &paper.sources;
    select_titles(&sources.history, &sources.project, "main.tex", &[]).await;
    assert!(checked.edits(&ids, sources).await.is_err());
}

#[tokio::test]
async fn keeps_decimals_signs_and_grouping() {
    let paper = paper(
        "\\section{Results}\nA total of 1,234.5 units, a shift of $−0.3$~K, a gain of +2~K \
         and a level of 3.20~K, then 3.2~K again and \\num{7.5} at $25^{\\circ}$C.\n",
        &["Results"],
    )
    .await;
    paper.write(
        "r.csv",
        "region,v\ntotal,2345.67\nshift,-0.44\ngain,3.4\nlevel,3.204\nsame,3.2\nnum,8\ndeg,26\n",
    );
    let mut claims = Vec::new();
    for (region, quote, number) in [
        ("total", "total of 1,234.5 units", "1,234.5"),
        ("shift", "shift of $−0.3$~K", "−0.3"),
        ("gain", "gain of +2~K", "+2"),
        ("level", "level of 3.20~K", "3.20"),
        ("same", "then 3.2~K", "3.2"),
        ("num", "\\num{7.5}", "7.5"),
        ("deg", "$25^{\\circ}$C", "25"),
    ] {
        let id = linked(&paper, region, "u").await;
        claims.push(claim(quote, number, &id, "u"));
    }
    let (report, _) = review(&paper, &claims).await;
    let found: Vec<_> = report
        .claims
        .iter()
        .map(|c| (c.number.as_str(), c.status, c.replacement.as_deref()))
        .collect();
    assert_eq!(
        found,
        [
            ("1,234.5", Status::Outdated, Some("2,345.7")),
            ("−0.3", Status::Outdated, Some("−0.4")),
            ("+2", Status::Outdated, Some("+3")),
            ("3.20", Status::Verified, None),
            ("3.2", Status::Verified, None),
            ("7.5", Status::Outdated, Some("8.0")),
            ("25", Status::Outdated, Some("26")),
        ]
    );
}

#[tokio::test]
async fn flags_without_a_replacement_and_never_prints_negative_zero() {
    let paper = paper(
        "\\section{Results}\nA change of 0.4~K, a rise to 1.5~K, a level of -0.2~K \
         and a figure value of 6~K.\n\\label{fig:a}\n",
        &["Results"],
    )
    .await;
    paper.write("figures/a.png", "old");
    paper.write("r.csv", "region,v\nsign,-1\nword,9\nzero,-0.01\n");
    paper.write("s.csv", "region,v\nfig,6\n");
    let sign = linked(&paper, "sign", "K").await;
    let word = linked(&paper, "word", "K").await;
    let zero = linked(&paper, "zero", "K").await;
    let mut figure = link("s.csv", cell("v", "fig"));
    figure.figure = Some("fig:a".into());
    figure.image = Some("figures/a.png".into());
    results::save(&paper.sources, figure).await.unwrap();
    paper.write("s.csv", "region,v\nfig,7\n");

    let mut wording = claim("rise to 1.5~K", "1.5", &word, "K");
    // Left out, it counts as true.
    wording.as_object_mut().unwrap().remove("wording_depends");
    let (report, checked) = review(
        &paper,
        &[
            claim("change of 0.4~K", "0.4", &sign, "K"),
            wording,
            claim("level of -0.2~K", "-0.2", &zero, "K"),
            claim("value of 6~K", "6", "r4", "K"),
        ],
    )
    .await;
    assert!(checked.is_none(), "nothing may be applied");
    let reasons: Vec<&str> = report
        .claims
        .iter()
        .map(|c| {
            assert_eq!(
                (c.status, c.replacement.as_deref()),
                (Status::Outdated, None)
            );
            c.reason.as_deref().unwrap()
        })
        .collect();
    assert!(reasons[0].contains("sign"));
    assert!(reasons[1].contains("wording"));
    assert!(reasons[2].contains("sign"));
    assert!(reasons[3].contains("figure"));
    assert_eq!(report.claims[2].current.as_deref(), Some("0.0"));
}

#[tokio::test]
async fn refuses_places_that_are_unclear_or_not_a_result() {
    let paper = paper(
        "\\section{Results}\nThe north warmed by 3.1~K and the south warmed by 3.1~K too.\n\n\
         See Figure~\\ref{fig:2} from \\cite{x2020} for 2019–2020 and $1.2\\times10^3$ sites, \
         run7 on 5 March 2021, between 4--6~K, version 8.9.1 in 10$^{3}$ and 1\\,500 cells.\n",
        &["Results"],
    )
    .await;
    paper.write("r.csv", "region,v\nnorth,9\n");
    let north = linked(&paper, "north", "K").await;
    let ambiguous = |quote: &str, number: &str| claim(quote, number, &north, "K");

    // The same words for both regions do not say which is meant.
    let (report, _) = review(&paper, &[ambiguous("warmed by 3.1~K", "3.1")]).await;
    assert_eq!(only(&report).status, Status::Unverifiable);
    assert!(only(&report)
        .reason
        .as_deref()
        .unwrap()
        .starts_with("Ambiguous"));
    // Quoted with its region it is one place, even across a line break.
    let (report, _) = review(&paper, &[ambiguous("The north\nwarmed by 3.1~K", "3.1")]).await;
    assert_eq!(only(&report).replacement.as_deref(), Some("9.0"));
    let (report, _) = review(
        &paper,
        &[ambiguous("3.1~K and the south warmed by 3.1~K", "3.1")],
    )
    .await;
    assert!(only(&report)
        .reason
        .as_deref()
        .unwrap()
        .starts_with("Ambiguous"));

    for (quote, number) in [
        ("Figure~\\ref{fig:2}", "2"),
        ("\\cite{x2020}", "2020"),
        ("2019–2020", "2019"),
        ("2019–2020", "2020"),
        ("$1.2\\times10^3$", "1.2"),
        ("$1.2\\times10^3$", "10"),
        ("$1.2\\times10^3$", "3"),
        ("run7", "7"),
        ("5 March 2021", "5"),
        ("5 March 2021", "2021"),
        ("4--6~K", "4"),
        ("4--6~K", "6"),
        ("version 8.9.1", "8.9"),
        ("in 10$^{3}$", "3"),
        ("1\\,500 cells", "500"),
        ("1\\,500 cells", "1"),
    ] {
        let (report, checked) = review(&paper, &[ambiguous(quote, number)]).await;
        let found = only(&report);
        assert_eq!(found.status, Status::Unverifiable, "{quote} {number}");
        assert!(found.replacement.is_none() && checked.is_none());
    }
}

#[tokio::test]
async fn units_disagreements_and_missing_links_propose_nothing() {
    let paper = paper(
        "\\section{Results}\nWe found 3.0~K, 4.0~mm, 5.0~K and 6.0~K here.\n",
        &["Results"],
    )
    .await;
    paper.write("r.csv", "region,v\na,30\nb,40\n");
    let a = linked(&paper, "a", "K").await;
    let b = linked(&paper, "b", "K").await;
    let (report, checked) = review(
        &paper,
        &[
            claim("found 3.0~K", "3.0", &a, "K"),
            claim("We found 3.0", "3.0", &b, "K"),
            claim("4.0~mm", "4.0", &a, "mm"),
            claim("5.0~K", "5.0", "", "K"),
            claim("6.0~K here", "6.0", &a, " K "),
            claim("and 6.0~K", "6.0", &a, "K"),
            claim("never written 8.0", "8.0", &a, "K"),
            json!({ "quote": "5.0~K" }),
        ],
    )
    .await;
    let found: Vec<_> = report
        .claims
        .iter()
        .map(|c| (c.number.as_str(), c.status))
        .collect();
    assert_eq!(
        found,
        [
            ("3.0", Status::Conflicting),
            ("3.0", Status::Conflicting),
            ("4.0", Status::Unverifiable),
            ("5.0", Status::Unverifiable),
            ("6.0", Status::Outdated),
        ]
    );
    assert!(report.claims[2]
        .reason
        .as_deref()
        .unwrap()
        .starts_with("Units"));
    assert_eq!(
        report.claims[3].reason.as_deref(),
        Some("No linked result.")
    );
    // One made up, one without its number.
    assert_eq!(report.discarded, 2);
    assert_eq!(checked.unwrap().claims.len(), 1);
}

#[tokio::test]
async fn findings_need_a_real_quote_and_supplied_evidence() {
    let paper = paper(
        "\\section{Methods}\nWe average every site.\nThen we subtract the mean.\n",
        &["Methods"],
    )
    .await;
    std::fs::write(paper.folder.join("out/fit.py"), "a = 1\nb = median(a)\n").unwrap();
    let excerpt = Attachment::Excerpt {
        folder: "f1".into(),
        path: "out/fit.py".into(),
        from: 1,
        to: 2,
    };
    let finding = |quote: &str, source: &str, from: usize, to: usize| {
        json!({ "category": "methods", "quote": quote, "status": "inconsistent", "explanation": "e",
            "evidence": [{ "source": source, "from": from, "to": to }] })
    };
    let reply = json!({ "claims": [], "findings": [
        finding("We average every site.", "code/out/fit.py", 2, 2),
        finding("b = median(a)", "Methods", 1, 2),
        finding("We take the median.", "Methods", 1, 1),
        finding("We average", "Methods", 1, 4),
        finding("We average", "code/out/other.py", 1, 1),
        finding("We average", "code/out/fit.py", 2, 1),
        { "category": "style", "quote": "We average", "status": "consistent" },
        { "category": "units", "quote": "We average", "status": "verified" },
        { "category": "units", "quote": "We average", "status": "consistent" },
    ] });
    let built = check(&paper, &[excerpt]).await;
    assert!(built.input().contains("median(a)"));
    let (report, _) = built.review(&reply.to_string()).await.unwrap();
    assert_eq!((report.findings.len(), report.discarded), (3, 6));
    assert_eq!(report.findings[0].line, Some(4));
    assert_eq!(report.findings[0].section.as_deref(), Some("Methods"));
    assert_eq!(
        report.findings[2].path, None,
        "quoted from the code, so last"
    );

    for bad in ["Sure! {}", "{}", "{\"claims\":[]}"] {
        let error = check(&paper, &[]).await.review(bad).await.err().unwrap();
        assert_eq!(error, UNREADABLE);
    }
}
