use super::*;

use std::sync::atomic::{AtomicU64, Ordering};

struct Paper {
    temp: PathBuf,
    project: Project,
}

impl Paper {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = std::env::temp_dir().join(format!(
            "underleaf-visibility-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("paper")).unwrap();
        std::fs::create_dir_all(temp.join("history")).unwrap();
        let paper = Self {
            project: Project::open(temp.join("paper")).unwrap(),
            temp,
        };
        for (path, text) in files {
            paper.write(path, text);
        }
        paper
    }

    /// A paper whose main document has this body.
    fn body(body: &str) -> Self {
        Self::new(&[("main.tex", &document(body))])
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.temp.join("paper").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn set(&self, body: &str) {
        self.write("main.tex", &document(body));
    }

    fn dir(&self) -> PathBuf {
        self.temp.join("history")
    }

    async fn outline(&self) -> Outline {
        outline(&self.dir(), &self.project, "main.tex", Use::Export)
            .await
            .unwrap()
    }

    async fn select(&self, titles: &[&str]) {
        let outline = self.outline().await;
        let ids: Vec<String> = outline
            .sections
            .iter()
            .filter(|r| titles.contains(&r.section.title.as_str()))
            .map(|r| r.section.id.clone())
            .collect();
        select(
            &self.dir(),
            &self.project,
            "main.tex",
            Use::Export,
            &ids,
            &outline.revision,
        )
        .await
        .unwrap();
    }

    async fn visible(&self, usage: Use) -> Visible {
        Visible::load(&self.dir(), &self.project, "main.tex", usage, None)
            .await
            .unwrap()
    }

    async fn text(&self) -> String {
        let visible = self.visible(Use::Export).await;
        visible.passages().iter().map(|p| p.text.as_str()).collect()
    }

    async fn state(&self, title: &str) -> Visibility {
        let outline = self.outline().await;
        outline
            .sections
            .iter()
            .find(|r| r.section.title == title)
            .unwrap()
            .state
    }

    /// Selects every section except those titled "Secret" and returns what is visible.
    async fn everything_but_secret(&self) -> String {
        let outline = self.outline().await;
        let titles: Vec<String> = outline
            .sections
            .iter()
            .map(|r| r.section.title.clone())
            .filter(|t| t != "Secret")
            .collect();
        self.select(&titles.iter().map(String::as_str).collect::<Vec<_>>())
            .await;
        self.text().await
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp);
    }
}

fn document(body: &str) -> String {
    format!("\\documentclass{{article}}\nPREAMBLE\n\\begin{{document}}\n{body}\n\\end{{document}}\nAFTEREND\n")
}

const TWO: &str = "\\section{Open}\npublic words\n\\section{Secret}\nhidden words";

#[tokio::test]
async fn nothing_is_visible_by_default_or_with_a_damaged_file() {
    let paper = Paper::body(TWO);
    assert!(paper.visible(Use::Export).await.passages().is_empty());
    assert!(paper.visible(Use::Ai).await.passages().is_empty());
    paper.select(&["Open"]).await;
    std::fs::write(paper.dir().join(SELECTION_FILE), "not json").unwrap();
    assert!(paper.visible(Use::Export).await.passages().is_empty());
}

#[tokio::test]
async fn only_the_selection_is_visible_and_export_grants_no_ai_access() {
    let paper = Paper::body(&format!("title words\n{TWO}"));
    paper.select(&["Open"]).await;
    assert_eq!(paper.text().await, "\\section{Open}\npublic words\n");
    for usage in [Use::Ai, Use::Grammar] {
        let ai = paper.visible(usage).await;
        assert!(ai.passages().is_empty());
        assert_eq!(ai.withheld(), 0);
    }
    paper.select(&[FRONT_MATTER]).await;
    assert_eq!(paper.text().await.trim(), "title words");
}

#[tokio::test]
async fn sections_for_other_ai_features_are_not_checked_for_grammar() {
    let paper = Paper::body(TWO);
    select_titles(&paper.dir(), &paper.project, "main.tex", &["Open"]).await;
    assert_eq!(paper.visible(Use::Ai).await.passages().len(), 1);
    assert!(paper.visible(Use::Grammar).await.passages().is_empty());
}

#[tokio::test]
async fn narrow_cannot_widen() {
    let paper = Paper::body(TWO);
    paper.select(&["Open"]).await;
    let ids: Vec<String> = paper
        .outline()
        .await
        .sections
        .iter()
        .map(|r| r.section.id.clone())
        .collect();
    let load = |narrow: Vec<String>| {
        let paper = &paper;
        async move {
            Visible::load(
                &paper.dir(),
                &paper.project,
                "main.tex",
                Use::Export,
                Some(&narrow),
            )
            .await
            .unwrap()
        }
    };
    assert_eq!(load(ids.clone()).await.passages().len(), 1);
    assert!(load(vec![ids[1].clone()]).await.passages().is_empty());
    assert!(load(Vec::new()).await.passages().is_empty());
}

#[tokio::test]
async fn sections_span_files_and_includes_resolve_and_cycle_safely() {
    let paper = Paper::new(&[
        (
            "main.tex",
            &document(
                "\\section{Open}\nfirst\n\\input{parts/a}\nlast\n\\subfile{parts/sub}\n\\input{main}",
            ),
        ),
        ("parts/a.tex", "from a\n\\input{b}\n"),
        // Resolved beside the including file, as there is none beside the main document.
        ("parts/b.tex", "from b\n\\input{parts/a}\n\\section{Secret}\nhidden\n"),
        (
            "parts/sub.tex",
            "\\documentclass[../main]{subfiles}\nSUBPREAMBLE\n\\begin{document}\nsub body\n\\end{document}\nSUBAFTER\n",
        ),
    ]);
    paper.select(&["Open"]).await;
    let visible = paper.visible(Use::Export).await;
    let paths: Vec<&str> = visible.passages().iter().map(|p| p.path.as_str()).collect();
    assert_eq!(paths, ["main.tex", "parts/a.tex", "parts/b.tex"]);
    let text = paper.text().await;
    assert!(!text.contains("hidden") && !text.contains("PREAMBLE") && !text.contains("\\input"));
    paper.select(&["Secret"]).await;
    let text = paper.text().await;
    assert!(text.contains("hidden") && text.contains("last") && text.contains("sub body"));
    assert!(!text.contains("SUB") && !text.contains("AFTEREND"));
    let warnings = paper.outline().await.warnings;
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[tokio::test]
async fn hidden_source_is_blanked_without_moving_utf16_offsets() {
    let paper = Paper::body(
        "\\section{Open}\n𝛼 kept % 𝛼 secret\n\\iffalse 𝛼 secret \\fi after\n\\begin{comment}\n\\section{Fake}\nsecret\n\\end{comment}\n50\\% and \\verb|%| stay\n\\begin{verbatim}\n\\section{Verbatim} % kept\n\\end{verbatim}\n\\url{a%b} end\n",
    );
    assert_eq!(paper.outline().await.sections.len(), 1);
    paper.select(&["Open"]).await;
    let source = document_of(&paper);
    let units: Vec<u16> = source.encode_utf16().collect();
    let visible = paper.visible(Use::Export).await;
    for p in visible.passages() {
        assert_eq!(p.text.encode_utf16().count(), p.to - p.from);
        let original = String::from_utf16(&units[p.from..p.to]).unwrap();
        assert_eq!(original.matches('\n').count(), p.text.matches('\n').count());
        assert_eq!(
            original.find("after"),
            p.text
                .find("after")
                .map(|_| original.find("after").unwrap())
        );
        let at = p.text[..p.text.find("after").unwrap()]
            .encode_utf16()
            .count()
            + p.from;
        assert_eq!(String::from_utf16(&units[at..at + 5]).unwrap(), "after");
    }
    let text = paper.text().await;
    assert!(!text.contains("secret"), "{text}");
    for kept in [
        "𝛼 kept",
        "50\\% and \\verb|%| stay",
        "% kept",
        "\\url{a%b} end",
    ] {
        assert!(text.contains(kept), "{kept} missing from {text}");
    }
}

fn document_of(paper: &Paper) -> String {
    std::fs::read_to_string(paper.temp.join("paper/main.tex")).unwrap()
}

#[tokio::test]
async fn windows_line_endings_use_editor_offsets() {
    let paper = Paper::new(&[(
        "main.tex",
        "\\begin{document}\r\n\r\n\\section{Open}\r\nwords\r\n\\end{document}\r\n",
    )]);
    paper.select(&["Open"]).await;
    let visible = paper.visible(Use::Export).await;
    let passage = &visible.passages()[0];
    assert_eq!((passage.from, passage.line), (18, 3));
    assert_eq!(passage.text, "\\section{Open}\nwords\n");
}

#[tokio::test]
async fn renamed_duplicated_and_deleted_headings_are_withheld() {
    let body = "\\section{One}\nfirst\n\\section{Two}\nsecond";
    for changed in [
        "\\section{Uno}\nfirst\n\\section{Two}\nsecond",
        "\\section{One}\nfirst\n\\section{Two}\nsecond\n\\section{One}\nthird",
        "\\subsection{One}\nfirst\n\\section{Two}\nsecond",
        "first\n\\section{Two}\nsecond",
    ] {
        let paper = Paper::body(body);
        paper.select(&["One"]).await;
        paper.set(changed);
        assert!(paper.text().await.is_empty(), "{changed}");
        assert_eq!(paper.visible(Use::Export).await.withheld(), 1, "{changed}");
    }
}

#[tokio::test]
async fn deleting_a_hidden_heading_does_not_expose_its_body() {
    let paper = Paper::body(TWO);
    paper.select(&["Open"]).await;
    for merged in [
        "\\section{Open}\npublic words\nhidden words",
        "\\section{Open}\npublic words\n% \\section{Secret}\nhidden words",
    ] {
        paper.set(merged);
        assert!(paper.text().await.is_empty());
        assert_eq!(paper.state("Open").await, Visibility::Changed);
    }
}

#[tokio::test]
async fn a_selection_made_on_an_outdated_outline_is_rejected() {
    let paper = Paper::body(TWO);
    let seen = paper.outline().await;
    let ids = vec![seen.sections[0].section.id.clone()];
    paper.set("\\section{Open}\npublic words\nhidden words");
    let result = select(
        &paper.dir(),
        &paper.project,
        "main.tex",
        Use::Export,
        &ids,
        &seen.revision,
    )
    .await;
    assert!(result.is_err());
    assert!(paper.text().await.is_empty());
}

#[tokio::test]
async fn reordered_twin_sections_need_a_new_selection() {
    let paper = Paper::body("\\section{Notes}\nalpha\n\\section{Notes}\nbeta\n\\section{End}\nz");
    let outline = paper.outline().await;
    select(
        &paper.dir(),
        &paper.project,
        "main.tex",
        Use::Export,
        &[outline.sections[0].section.id.clone()],
        &outline.revision,
    )
    .await
    .unwrap();
    assert!(paper.text().await.contains("alpha"));
    paper.set("\\section{Notes}\nbeta\n\\section{Notes}\nalpha\n\\section{End}\nz");
    assert!(paper.text().await.is_empty());
}

#[tokio::test]
async fn macros_that_start_sections_block_the_sections_using_them() {
    let paper = Paper::new(&[
        (
            "main.tex",
            &document("\\section{Open}\npublic\n\\chapterish{Secret}\nhidden\n\\section{Loads}\n\\load{x}\nhidden too\n\\section{Env}\n\\begin{boxed}hidden\\end{boxed}\n\\section{Fine}\nfine"),
        ),
        (
            "macros.sty",
            "\\newcommand{\\inner}[1]{\\subsection{#1}}\n\\def\\chapterish#1{\\inner{#1}}\n\\newcommand{\\load}[1]{\\input{parts/#1}}\n\\newenvironment{boxed}{\\section*{Box}}{}\n",
        ),
    ]);
    paper.select(&["Open", "Loads", "Env", "Fine"]).await;
    let text = paper.text().await;
    assert_eq!(text, "\\section{Fine}\nfine\n");
    let outline = paper.outline().await;
    assert_eq!(outline.sections.iter().filter(|r| r.blocked).count(), 3);
}

#[tokio::test]
async fn uncertain_structure_withholds_the_following_text() {
    for body in [
        "\\section{Open}\npublic\n\\input{missing}\nSECRET",
        "\\section{Open}\npublic\n\\import{dir/}{file}\nSECRET",
        "\\section{Open}\npublic\n\\input{\\name}\nSECRET",
        "\\section{Open}\npublic\n\\iffalse\n\\ifthenelse{a}{b}{c}\n\\fi\nSECRET",
        "\\section{Open}\npublic\n\\iffalse\nSECRET",
        "\\section{Open}\npublic\n\\begin{comment}\nSECRET",
        "\\section{Open}\npublic\n\\iffalse\n\\else\n\\section{Secret}\n\\fi\nSECRET",
        "\\section{Open}\npublic\n\\iftrue\\else\\section{Skipped}\\fi\nSECRET",
        "\\section{Open}\npublic\n\\ifthenelse{\\boolean{x}}{\\section{Skipped}}{}\nSECRET",
        "\\section{Open}\npublic\n\\section\nSECRET",
        "\\section{Open}\npublic\n\\iffalse \\iffalse a \\fi SECRET \\fi",
        "\\section{Open}\npublic\n\\iftrue \\if@twocolumn a\\fi \\section{Skipped}\\fi SECRET",
        "\\section{Open}\npublic\n\\iftrue \\ifpackaged a\\fi \\section{Skipped}\\fi SECRET",
    ] {
        let paper = Paper::body(body);
        paper.select(&["Open"]).await;
        let text = paper.text().await;
        assert!(text.contains("public"), "{body}: {text}");
        assert!(!text.contains("SECRET"), "{body}: {text}");
    }
}

#[tokio::test]
async fn headings_are_found_however_they_are_written() {
    for heading in [
        "\\section*{Secret}",
        "\\section[Short]{Secret}",
        "\\section\n% note\n{Secret}",
        "\\addsec{Secret}",
        "\\let\\ifx\\iffalse\n\\section{Secret}",
        "\\url{a%b} \\section{Secret}",
        "\\url |a%b| \\section{Secret}",
        "\\lstinline|%| \\section{Secret}",
        "\\newif\\ifdraft\n\\draftfalse\n\\section{Secret}",
    ] {
        let paper = Paper::body(&format!("\\section{{Open}}\npublic\n{heading}\nhidden"));
        let text = paper.everything_but_secret().await;
        assert!(text.contains("public"), "{heading}: {text}");
        assert!(!text.contains("hidden"), "{heading}: {text}");
    }
}

#[tokio::test]
async fn included_files_that_end_early_do_not_move_text_between_sections() {
    let paper = Paper::new(&[
        (
            "main.tex",
            &document("\\section{Open}\npublic\n\\input{part}\nSECRET"),
        ),
        ("part.tex", "\\ifdraft\\endinput\\fi\n\\section{Secret}\n"),
        ("defs.tex", "\\newif\\ifdraft\n"),
    ]);
    paper.select(&["Open"]).await;
    assert!(!paper.text().await.contains("SECRET"));
}

#[tokio::test]
async fn documents_without_a_body_show_nothing() {
    let paper = Paper::new(&[("main.tex", "\\section{Open}\nwords")]);
    let outline = paper.outline().await;
    assert!(outline.sections.is_empty());
    assert_eq!(outline.warnings.len(), 1);
}

#[tokio::test]
async fn renders_gaps_and_withholds_references_into_them() {
    let paper = Paper::body(
        "\\section{Shown}\nSee \\ref{sec:secret} and \\cref{sec:shown, fig:hidden} here.\
         \\label{sec:shown}\n\
         \\section{Secret title}\n\\label{sec:secret}\nHidden words.\n\
         \\section{After \\ref{fig:hidden}}\nMore of \\hyperref[sec:secret]{this} and \
         \\href{https://example.invalid}{a link}.\n\
         \\section{Last}\nAlso hidden.\n",
    );
    paper.select(&["Shown", "After fig:hidden"]).await;
    let text = paper.visible(Use::Export).await.render();
    for hidden in [
        "sec:secret",
        "fig:hidden",
        "Secret",
        "Hidden words",
        "Also",
        "Last",
        "main.tex",
    ] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    assert!(text.starts_with("Parts of this manuscript have been redacted"));
    let body: Vec<&str> = text.split("\n\n").skip(1).collect();
    let body = body.join("\n\n");
    let expected = [
        "[Section: Shown]",
        "\\section{Shown}",
        "See \\ref{[withheld]} and \\cref{sec:shown, [withheld]} here.\\label{sec:shown}",
        "[REDACTED]",
        "[Section: After [withheld]]",
        "\\section{After \\ref{[withheld]}}",
        "More of \\hyperref[[withheld]]{this} and \\href{https://example.invalid}{a link}.",
        "[REDACTED]",
    ];
    assert_eq!(body, expected.join("\n"));
}

#[tokio::test]
async fn renders_a_complete_selection_without_notice() {
    let paper = Paper::body("\\section{Only}\nSee \\ref{a} here.\\label{a}\n");
    paper.select(&["Only"]).await;
    let text = paper.visible(Use::Export).await.render();
    assert_eq!(
        text,
        "[Section: Only]\n\\section{Only}\nSee \\ref{a} here.\\label{a}"
    );
}
