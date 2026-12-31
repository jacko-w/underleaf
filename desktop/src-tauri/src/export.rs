//! Markdown export: cross-reference numbers from the last build, and writing the files.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, State};
use texcraft_core::project::{FileNode, Project};
use texcraft_core::DEFAULT_OUTPUT_DIR;

use crate::{err, AppState, CmdResult};

#[derive(Serialize, Default)]
pub(crate) struct Aux {
    aux: Vec<String>,
    problems: Vec<String>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn newest_source(project: &Project, nodes: &[FileNode]) -> Option<SystemTime> {
    nodes
        .iter()
        .filter_map(|node| match &node.children {
            Some(children) => newest_source(project, children),
            None if node.name.ends_with(".tex") => modified(&project.resolve(&node.path).ok()?),
            None => None,
        })
        .max()
}

/// The `.aux` files of the main document and everything it `\include`s.
fn read_aux(project: &Project, main: &str) -> Result<Aux> {
    let build = project.resolve(DEFAULT_OUTPUT_DIR)?;
    let stem = Path::new(main)
        .file_stem()
        .context("invalid main document")?
        .to_string_lossy()
        .into_owned();
    let mut out = Aux::default();
    let newest = newest_source(project, &project.tree(&[])?);
    let main_dir = Path::new(main).parent().unwrap_or(Path::new(""));
    let mut pending = vec![format!("{stem}.aux")];
    let mut seen = 0;
    let mut stale = false;
    while let Some(name) = pending.pop() {
        seen += 1;
        let path = project.resolve(&format!("{DEFAULT_OUTPUT_DIR}/{name}"))?;
        let Ok(bytes) = std::fs::read(&path) else {
            out.problems.push(if seen == 1 {
                "No numbers from a build. Compile the project, then export again.".into()
            } else {
                format!("{name} is missing from the build. Recompile to number references.")
            });
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        // The main file must be newer than every source; a chapter's than its own.
        let source = if seen == 1 {
            newest
        } else {
            let tex = main_dir.join(name.replace(".aux", ".tex"));
            project
                .resolve(&tex.to_string_lossy())
                .ok()
                .and_then(|p| modified(&p))
        };
        stale |= matches!((modified(&path), source), (Some(aux), Some(tex)) if aux < tex);
        for line in text.lines() {
            let include = line
                .strip_prefix("\\@input{")
                .and_then(|rest| rest.strip_suffix('}'));
            if let Some(include) = include {
                let inside = project
                    .resolve(&format!("{DEFAULT_OUTPUT_DIR}/{include}"))
                    .is_ok_and(|p| p.starts_with(&build));
                if inside && seen < 500 {
                    pending.push(include.to_owned());
                }
            }
        }
        out.aux.push(text);
    }
    if stale {
        out.problems
            .push("The sources changed since the last build. Recompile to update numbers.".into());
    }
    Ok(out)
}

fn valid_name(name: &str) -> bool {
    name == "manuscript.md"
        || name
            .strip_prefix("Figure_")
            .and_then(|rest| rest.rsplit_once('.'))
            .is_some_and(|(stem, extension)| {
                !stem.is_empty()
                    && stem
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                    && matches!(extension, "png" | "jpg" | "jpeg")
            })
}

/// Where `name` goes, if the folder and name are acceptable and nothing is there yet.
fn target(folder: &Path, name: &str, forbidden: &[PathBuf]) -> Result<PathBuf> {
    ensure!(valid_name(name), "Invalid export file name.");
    let folder = folder
        .canonicalize()
        .context("Choose an existing folder.")?;
    ensure!(folder.is_dir(), "Choose a folder.");
    ensure!(
        !forbidden.iter().any(|dir| folder.starts_with(dir)),
        "Choose a folder outside the project and backup storage."
    );
    let path = folder.join(name);
    if path.symlink_metadata().is_ok() {
        bail!("{name} already exists in that folder. Choose another folder.");
    }
    Ok(path)
}

fn write_new(folder: &Path, name: &str, bytes: &[u8], forbidden: &[PathBuf]) -> Result<()> {
    let path = target(folder, name, forbidden)?;
    let mut file = std::fs::File::create_new(&path)?;
    if let Err(error) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(error.into());
    }
    Ok(())
}

fn forbidden(app: &AppHandle, project: &Project) -> Result<Vec<PathBuf>> {
    let data = app.path().app_local_data_dir()?;
    let mut dirs = vec![project.root().to_path_buf()];
    for dir in [
        data.join("backups"),
        data.with_file_name("me.aliperti.texcraft").join("backups"),
    ] {
        if let Ok(dir) = dir.canonicalize() {
            dirs.push(dir);
        }
    }
    Ok(dirs)
}

#[tauri::command]
pub(crate) async fn export_aux(state: State<'_, AppState>) -> CmdResult<Aux> {
    let project = state.project()?;
    let main = project.main_document().ok_or("No main document")?;
    tokio::task::spawn_blocking(move || read_aux(&project, &main).map_err(err))
        .await
        .map_err(err)?
}

/// Checked before the first write, so a clash leaves the folder untouched.
#[tauri::command]
pub(crate) async fn check_export(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: PathBuf,
    names: Vec<String>,
) -> CmdResult<()> {
    let forbidden = forbidden(&app, &state.project()?).map_err(err)?;
    for name in names {
        target(&folder, &name, &forbidden).map_err(err)?;
    }
    Ok(())
}

fn percent_decode(text: &str) -> Result<String> {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        if *first == b'%' {
            let hex = tail.get(..2).context("Invalid export header.")?;
            bytes.push(u8::from_str_radix(std::str::from_utf8(hex)?, 16)?);
            rest = &tail[2..];
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    Ok(String::from_utf8(bytes)?)
}

/// Creates one new file of an export: raw contents, with `folder` and `name` headers.
#[tauri::command]
pub(crate) async fn write_export(
    app: AppHandle,
    state: State<'_, AppState>,
    request: Request<'_>,
) -> CmdResult<()> {
    let header = |key: &str| -> CmdResult<String> {
        let value = request.headers().get(key).ok_or("Missing export header")?;
        percent_decode(value.to_str().map_err(err)?).map_err(err)
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Missing export contents".into());
    };
    let forbidden = forbidden(&app, &state.project()?).map_err(err)?;
    let folder = PathBuf::from(header("folder")?);
    write_new(&folder, &header("name")?, bytes, &forbidden).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("underleaf-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("paper/out")).unwrap();
        std::fs::create_dir_all(dir.join("chosen")).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn rejects_traversal_the_project_and_existing_files() {
        let dir = temp("write");
        let forbidden = [dir.join("paper")];
        let chosen = dir.join("chosen");
        for name in [
            "../manuscript.md",
            "Figure_/../x.png",
            "Figure_1.svg",
            "Figure_.png",
            "notes.md",
            "/tmp/manuscript.md",
        ] {
            assert!(
                write_new(&chosen, name, b"x", &forbidden).is_err(),
                "{name}"
            );
        }
        for folder in ["paper", "paper/out", "chosen/../paper"] {
            let result = write_new(&dir.join(folder), "manuscript.md", b"x", &forbidden);
            assert!(result.is_err(), "{folder}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("paper"), dir.join("link")).unwrap();
            assert!(write_new(&dir.join("link"), "manuscript.md", b"x", &forbidden).is_err());
            std::os::unix::fs::symlink(dir.join("paper/new"), chosen.join("Figure_9.png")).unwrap();
            assert!(write_new(&chosen, "Figure_9.png", b"x", &forbidden).is_err());
            assert!(!dir.join("paper/new").exists());
        }
        write_new(&chosen, "Figure_2.1a.png", b"image", &forbidden).unwrap();
        write_new(&chosen, "manuscript.md", b"first", &forbidden).unwrap();
        assert!(write_new(&chosen, "manuscript.md", b"second", &forbidden).is_err());
        assert_eq!(
            std::fs::read(chosen.join("manuscript.md")).unwrap(),
            b"first"
        );
        assert_eq!(percent_decode("a%20b%C3%A9").unwrap(), "a bé");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_the_aux_files_of_included_chapters() {
        let dir = temp("aux").join("paper");
        let project = Project::open(&dir).unwrap();
        assert_eq!(read_aux(&project, "main.tex").unwrap().problems.len(), 1);
        std::fs::create_dir_all(dir.join(".texcraft/build/chapters")).unwrap();
        std::fs::write(
            dir.join(".texcraft/build/main.aux"),
            "\\relax\n\\@input{chapters/a.aux}\n\\@input{chapters/b.aux}\n",
        )
        .unwrap();
        std::fs::write(dir.join(".texcraft/build/chapters/a.aux"), "numbers").unwrap();
        let aux = read_aux(&project, "main.tex").unwrap();
        assert_eq!(aux.aux.len(), 2);
        assert_eq!(aux.problems.len(), 1);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
