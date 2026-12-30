//! Compare with the working tree and apply a reviewed version locally.
use super::*;
use std::collections::BTreeSet;

#[derive(Serialize)]
pub(crate) struct Preview {
    digest: String,
    files: Vec<Difference>,
    review: Option<Review>,
}

#[derive(Serialize)]
struct Difference {
    path: PathBuf,
    action: &'static str,
    current: Option<String>,
    saved: Option<String>,
}

fn fingerprint(path: &Path) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

fn same_file_contents(a: &Path, b: &Path) -> Result<bool> {
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    Ok(fingerprint(a)? == fingerprint(b)?)
}

fn text(path: &Path, budget: &mut usize) -> Result<Option<String>> {
    let size = path.metadata()?.len() as usize;
    if size > (*budget).min(512 * 1024) {
        return Ok(None);
    }
    let value = String::from_utf8(fs::read(path)?)
        .ok()
        .filter(|s| !s.contains('\0'));
    if value.is_some() {
        *budget -= size;
    }
    Ok(value)
}

impl History {
    pub(super) fn version(&self, id: u64) -> Result<Version> {
        let path = self.dir.join(id.to_string()).join("snapshot.json");
        let data = fs::read(path).map_err(|_| anyhow::anyhow!("Version no longer available."))?;
        let version: Version = serde_json::from_slice(&data)
            .map_err(|_| anyhow::anyhow!("Version no longer available."))?;
        ensure!(version.created == id, "Version no longer available.");
        Ok(version)
    }

    pub(super) fn saved_review(&self, version: &Version) -> Result<Option<Review>> {
        if version.reviewed.is_none() {
            return Ok(None);
        }
        let path = self
            .dir
            .join(version.created.to_string())
            .join("review.json");
        let review: Review = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            Some(review.content_digest()) == version.review_digest
                && Some(review.refreshed) == version.reviewed,
            "Review history is damaged."
        );
        Ok(Some(review))
    }

    fn preview(&self, id: u64) -> Result<Preview> {
        let _lock = WRITER.lock().unwrap();
        let version = self.version(id)?;
        let saved = self.dir.join(id.to_string()).join("project");
        let saved_snap = contents_with_hashes(&saved)?;
        ensure!(
            saved_snap.digest == version.digest && saved_snap.files == version.files,
            "This version is damaged."
        );
        let current_snap = contents_with_hashes(&self.root)?;
        let digest = current_snap.digest;
        let current_hashes = current_snap.hashes;
        let saved_hashes = saved_snap.hashes;
        let current_set: BTreeSet<_> = current_snap.files.into_iter().collect();
        let saved_set: BTreeSet<_> = saved_snap.files.into_iter().collect();
        let all_paths: Vec<PathBuf> = current_set.union(&saved_set).cloned().collect();
        let actions: Vec<&'static str> = all_paths
            .iter()
            .map(|path| {
                if !current_set.contains(path) {
                    "Add"
                } else if !saved_set.contains(path) {
                    "Remove"
                } else if current_hashes.get(path) == saved_hashes.get(path) {
                    "Unchanged"
                } else {
                    "Replace"
                }
            })
            .collect();

        // Give changed files first claim on the 4 MB preview budget so large unchanged
        // files earlier in the alphabet don't crowd out actual diffs.
        let mut budget = 4 * 1024 * 1024;
        let mut files: Vec<Option<Difference>> = (0..all_paths.len()).map(|_| None).collect();
        for pass_changed in [true, false] {
            for (idx, (path, &action)) in all_paths.iter().zip(&actions).enumerate() {
                if (action != "Unchanged") != pass_changed {
                    continue;
                }
                let a = self.root.join(path);
                let b = saved.join(path);
                files[idx] = Some(Difference {
                    path: path.clone(),
                    action,
                    current: if matches!(action, "Add" | "Unchanged") {
                        Some(String::new())
                    } else {
                        text(&a, &mut budget)?
                    },
                    saved: if action == "Remove" {
                        Some(String::new())
                    } else {
                        text(&b, &mut budget)?
                    },
                });
            }
        }
        Ok(Preview {
            digest,
            files: files.into_iter().flatten().collect(),
            review: self.saved_review(&version)?,
        })
    }

    fn restore_version(&self, id: u64, expected: &str) -> Result<()> {
        let _lock = WRITER.lock().unwrap();
        let version = self.version(id)?;
        let source = self.dir.join(id.to_string()).join("project");
        let stage = destination(
            &self.root,
            &PathBuf::from(format!(
                ".texcraft/restore-{}-{}",
                std::process::id(),
                now()
            )),
        )?;
        fs::create_dir(&stage)?;
        let result = (|| {
            // Stage before taking the safety copy, which can prune the oldest version.
            copy_project(&source, &stage, &version)?;
            self.save_version(false, Some(expected))?;
            let (current, digest) = contents(&self.root)?;
            ensure!(
                digest == expected,
                "The project changed during restore. Compare again."
            );
            apply(&self.root, &stage, &current, &version)
        })();
        // Retain displaced originals if rollback itself was interrupted.
        if result.is_ok() || !stage.join("previous").exists() {
            let _ = fs::remove_dir_all(stage);
        }
        result
    }
}

// Never replace the project folder. Its link, settings, Git data and other
// excluded entries must survive. Refuse collisions with directories or links.
fn destination(root: &Path, path: &Path) -> Result<PathBuf> {
    let mut dir = root.to_owned();
    for part in path.parent().unwrap().components() {
        dir.push(part);
        match dir.symlink_metadata() {
            Ok(meta) => ensure!(meta.is_dir(), "Restore blocked by a link or file."),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&dir)?,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(root.join(path))
}

fn apply(root: &Path, stage: &Path, current: &[PathBuf], version: &Version) -> Result<()> {
    let staged = stage.join("project");
    let old = stage.join("previous");
    fs::create_dir(&old)?;
    let mut moved = Vec::new();
    let mut installed = Vec::new();
    let mut needed: BTreeSet<_> = version.files.iter().collect();

    let result = (|| -> Result<()> {
        for path in current {
            let from = destination(root, path)?;
            ensure!(
                from.symlink_metadata()?.is_file(),
                "A project file changed during restore."
            );
            if needed.contains(path) && same_file_contents(&from, &staged.join(path))? {
                needed.remove(path);
                continue;
            }
            let to = destination(&old, path)?;
            fs::rename(&from, &to)?;
            moved.push((from, to));
        }
        for path in needed {
            let to = destination(root, path)?;
            // An exclusive link from the temporary copy cannot overwrite a new file.
            fs::hard_link(staged.join(path), &to)?;
            installed.push(to);
        }
        ensure!(
            contents(root)?.1 == version.digest,
            "Restored files failed verification."
        );
        Ok(())
    })();
    if let Err(error) = result {
        for path in installed {
            fs::remove_file(path)?;
        }
        for (original, previous) in moved {
            ensure!(
                original.symlink_metadata().is_err(),
                "Another editor created a file during recovery. Check version history."
            );
            fs::rename(previous, original)?;
        }
        fs::remove_dir_all(old)?;
        return Err(error.context("Restore cancelled. Your previous version was saved."));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn preview_version(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
) -> CmdResult<Preview> {
    let root = state.open_root().ok_or("No open project")?;
    tokio::task::spawn_blocking(move || {
        History::open(&app, &root)
            .map_err(err)?
            .preview(id)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn restore_version(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    digest: String,
) -> CmdResult<()> {
    let _compile = state.compile_lock.lock().await;
    let root = state.open_root().ok_or("No open project")?;
    tokio::task::spawn_blocking(move || {
        History::open(&app, &root)
            .map_err(err)?
            .restore_version(id, &digest)
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backups::tests::sample;

    #[tokio::test]
    #[ignore = "release benchmark requiring pdflatex and bibtex"]
    async fn offline_timings() -> Result<()> {
        use std::time::Instant;
        use texcraft_core::compiler::{compile, TeXEngine};

        for paragraphs in [1, 5000] {
            for run in 1..=3 {
                let (temp, history) = sample("timings");
                let root = &history.root;
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/fixture");
                for file in ["refs.bib", "chapters/method.tex", "figures/leaf.png"] {
                    let dest = root.join(file);
                    fs::create_dir_all(dest.parent().unwrap())?;
                    fs::copy(fixture.join(file), dest)?;
                }
                let main = root.join("main.tex");
                let prose = "A synthetic paragraph with an equation $x^2 + y^2$ and a reference to \\ref{sec:intro}.\n\n".repeat(paragraphs);
                let doc = fs::read_to_string(fixture.join("main.tex"))?
                    .replace("\\end{document}", &(prose + "\\end{document}"));
                fs::write(&main, &doc)?;
                let start = Instant::now();
                history.capture(false)?;
                let backup = start.elapsed();
                let id = history.versions()?[0].created;
                fs::write(&main, "replaced")?;
                let preview = history.preview(id)?;
                let start = Instant::now();
                history.restore_version(id, &preview.digest)?;
                let restore = start.elapsed();
                assert_eq!(fs::read_to_string(&main)?, doc);

                let out = root.join(".texcraft/build");
                let start = Instant::now();
                let first = compile(TeXEngine::PdfLaTeX, &main, &out).await?;
                assert!(first.success, "{:?}", first.errors);
                let cold = start.elapsed();
                fs::write(&main, doc.replace("Hello world", "Hello again"))?;
                let start = Instant::now();
                let second = compile(TeXEngine::PdfLaTeX, &main, &out).await?;
                assert!(second.success, "{:?}", second.errors);
                let edit = start.elapsed();
                println!("{paragraphs} paragraphs run {run}: backup {backup:?}, restore {restore:?}, first {cold:?}, edit {edit:?}");
                fs::remove_dir_all(temp)?;
            }
        }
        Ok(())
    }

    #[test]
    fn restore_and_undo_keep_the_link_and_current_review() -> Result<()> {
        let (temp, history) = sample("restore");
        let root = &history.root;
        let link = root.join(".olcli.json");
        fs::write(&link, r#"{"projectId":"test","projectName":"Sample"}"#)?;
        let history = History::at(&temp.join("underleaf"), root)?;
        let mut review: Review = serde_json::from_str(include_str!(
            "../../../../fixtures/olcli/comments_list.json"
        ))?;
        review.refreshed = 15;
        history.cache(&review)?;
        fs::write(root.join("figure.png"), [0, 255])?;
        history.capture(false)?;
        let id = history.versions()?[0].created;

        fs::remove_file(root.join("figure.png"))?;
        fs::write(root.join("main.tex"), "second")?;
        fs::write(root.join("notes.tex"), "notes")?;
        review.refreshed = 30;
        history.cache(&review)?;
        let preview = history.preview(id)?;
        assert_eq!(preview.review.unwrap().refreshed, 15);
        assert_eq!(
            preview.files.iter().map(|f| f.action).collect::<Vec<_>>(),
            ["Add", "Replace", "Remove"]
        );
        assert_eq!(preview.files[1].current.as_deref(), Some("second"));
        assert_eq!(preview.files[1].saved.as_deref(), Some("first"));
        history.restore_version(id, &preview.digest)?;
        assert_eq!(fs::read(root.join("figure.png"))?, [0, 255]);
        assert_eq!(fs::read(root.join("main.tex"))?, b"first");
        assert!(!root.join("notes.tex").exists());
        assert_eq!(checkout::linked_name(root).as_deref(), Some("Sample"));
        assert_eq!(history.review()?.unwrap().refreshed, 30);

        let previous = &history.versions()?[0];
        assert!(previous.before_restore);
        history.restore_version(previous.created, &history.preview(previous.created)?.digest)?;
        assert_eq!(contents(root)?.1, preview.digest);
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    #[test]
    fn stale_preview_and_failed_safety_copy_leave_work_untouched() -> Result<()> {
        let (temp, history) = sample("stale");
        history.capture(false)?;
        let id = history.versions()?[0].created;
        let preview = history.preview(id)?;
        let path = history.root.join("main.tex");
        fs::write(&path, "new edits")?;
        assert!(history.restore_version(id, &preview.digest).is_err());
        fs::write(history.dir.join(".pending"), "blocked")?;
        assert!(history
            .restore_version(id, &history.preview(id)?.digest)
            .is_err());
        assert_eq!(fs::read(path)?, b"new edits");
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    #[test]
    fn blocked_destination_rolls_back_earlier_replacements() -> Result<()> {
        let (temp, history) = sample("rollback");
        let path = history.root.join("z.tex");
        fs::write(&path, "original")?;
        history.capture(false)?;
        let id = history.versions()?[0].created;
        fs::remove_file(&path)?;
        fs::create_dir(&path)?;
        fs::write(history.root.join("main.tex"), "current")?;
        let preview = history.preview(id)?;
        assert!(history.restore_version(id, &preview.digest).is_err());
        assert_eq!(contents(&history.root)?.1, preview.digest);
        assert!(path.is_dir());
        fs::remove_dir_all(temp)?;
        Ok(())
    }
}
