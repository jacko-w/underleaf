//! Project-folder management for the dashboard: rename, move and trash whole projects.

use std::path::{Path, PathBuf};

use crate::{err, AppState, CmdResult};
use tauri::State;
use texcraft_core::project::Project;

/// Canonicalizes a project folder and refuses paths that must never be renamed/moved/trashed.
pub(crate) fn checked_project_dir(state: &AppState, root: &str) -> CmdResult<PathBuf> {
    checked_dir(state.open_root().as_deref(), root)
}

fn checked_dir(open_root: Option<&Path>, root: &str) -> CmdResult<PathBuf> {
    let path = Path::new(root)
        .canonicalize()
        .map_err(|_| format!("{root} no longer exists"))?;
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if path.parent().is_none() || Some(&path) == home.as_ref() || path.components().count() < 3 {
        return Err(format!("refusing to modify {}", path.display()));
    }
    if open_root == Some(path.as_path()) {
        return Err("close the project before changing its folder".into());
    }
    Ok(path)
}

/// Refuses to touch a folder an agent is compiling in: its TeX run would recreate the old path.
fn idle(root: &Path) -> CmdResult<Option<std::fs::File>> {
    Project::open(root)
        .and_then(|p| p.lock_idle())
        .map_err(|e| format!("{e:#}"))
}

fn valid_name(name: &str) -> CmdResult<&str> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) {
        return Err("invalid folder name".into());
    }
    Ok(name)
}

/// Renames the project folder in place. Returns the new absolute path.
#[tauri::command]
pub async fn rename_project_folder(
    state: State<'_, AppState>,
    root: String,
    new_name: String,
) -> CmdResult<String> {
    let open_root = state.open_root();
    tokio::task::spawn_blocking(move || {
        rename_checked(open_root.as_deref(), Path::new(&root), &new_name)
    })
    .await
    .map_err(err)?
}

/// Checks and renames a project folder, and the name saved in its settings. Pass the open
/// project's root as `open_root` to refuse renaming it.
pub(crate) fn rename_checked(
    open_root: Option<&Path>,
    root: &Path,
    new_name: &str,
) -> CmdResult<String> {
    let src = checked_dir(open_root, &root.to_string_lossy())?;
    let renamed = {
        let _idle = idle(&src)?;
        rename_dir(&src, new_name)?
    };
    // Otherwise the header would show the previous name again on the next open.
    if let Err(e) = Project::open(&renamed).and_then(|p| p.set_display_name(new_name.trim())) {
        tracing::warn!("cannot update the project name in its settings: {e:#}");
    }
    Ok(renamed)
}

fn rename_dir(src: &Path, new_name: &str) -> CmdResult<String> {
    let name = valid_name(new_name)?;
    let dst = src.parent().ok_or("invalid project folder")?.join(name);
    if dst == src {
        return Ok(dst.to_string_lossy().into_owned());
    }
    // On case-insensitive file systems a case-only rename finds the folder itself.
    let same_folder = matches!((dst.canonicalize(), src.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if dst.exists() && !same_folder {
        return Err(format!("{} already exists", dst.display()));
    }
    std::fs::rename(src, &dst).map_err(err)?;
    Ok(dst.to_string_lossy().into_owned())
}

/// Moves the project folder into `destination` (a parent directory), removing it from the
/// old location. Uses a rename when possible, otherwise copies, verifies and then deletes.
#[tauri::command]
pub async fn move_project_folder(
    state: State<'_, AppState>,
    root: String,
    destination: String,
) -> CmdResult<String> {
    let src = checked_project_dir(&state, &root)?;
    tokio::task::spawn_blocking(move || {
        let _idle = idle(&src)?;
        move_dir(&src, &destination, false)
    })
    .await
    .map_err(err)?
}

/// `force_copy` exercises the cross-volume path in tests.
fn move_dir(src: &Path, destination: &str, force_copy: bool) -> CmdResult<String> {
    let parent = Path::new(&destination)
        .canonicalize()
        .map_err(|_| format!("{destination} does not exist"))?;
    if !parent.is_dir() {
        return Err(format!("{} is not a folder", parent.display()));
    }
    if parent.starts_with(src) {
        return Err("a project cannot be moved inside itself".into());
    }
    let dst = parent.join(src.file_name().ok_or("invalid project folder")?);
    if dst == src {
        return Ok(dst.to_string_lossy().into_owned());
    }
    if dst.exists() {
        return Err(format!("{} already exists", dst.display()));
    }

    let (from, to) = (src.to_path_buf(), dst.clone());
    let renamed = if force_copy {
        Err(std::io::Error::other("forced copy"))
    } else {
        std::fs::rename(&from, &to)
    };
    match renamed {
        Ok(()) => {}
        // Different volume: copy everything, check it arrived, then remove the original.
        Err(_) => {
            let copied = copy_dir(&from, &to).and_then(|n| {
                let arrived = count_files(&to)?;
                if arrived == n {
                    Ok(())
                } else {
                    Err(std::io::Error::other(format!(
                        "copied {arrived} of {n} files"
                    )))
                }
            });
            if let Err(e) = copied {
                let _ = std::fs::remove_dir_all(&to);
                return Err(format!("move failed, the original was left untouched: {e}"));
            }
            std::fs::remove_dir_all(&from)
                .map_err(|e| format!("copied, but could not remove the old folder: {e}"))?;
        }
    }
    Ok(dst.to_string_lossy().into_owned())
}

/// Moves the project folder to the system Trash (recoverable).
#[tauri::command]
pub async fn trash_project_folder(state: State<'_, AppState>, root: String) -> CmdResult<()> {
    let open_root = state.open_root();
    tokio::task::spawn_blocking(move || {
        let path = checked_dir(open_root.as_deref(), &root)?;
        let _idle = idle(&path)?;
        trash::delete(&path).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Copies a directory tree; returns the number of files copied. Symlinks are recreated, not followed.
fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(dst)?;
    let mut files = 0;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if kind.is_dir() {
            files += copy_dir(&entry.path(), &target)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &target)?;
            files += 1;
        } else {
            std::fs::copy(entry.path(), &target)?;
            files += 1;
        }
    }
    Ok(files)
}

fn count_files(dir: &Path) -> std::io::Result<usize> {
    let mut n = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        n += if entry.file_type()?.is_dir() {
            count_files(&entry.path())?
        } else {
            1
        };
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("underleaf-test-{tag}-{}", std::process::id()))
            .canonicalize()
            .unwrap_or_else(|_| {
                let d = std::env::temp_dir()
                    .join(format!("underleaf-test-{tag}-{}", std::process::id()));
                std::fs::create_dir_all(&d).unwrap();
                d.canonicalize().unwrap()
            });
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("thesis/chapters")).unwrap();
        std::fs::write(dir.join("thesis/main.tex"), "\\documentclass{article}").unwrap();
        std::fs::write(dir.join("thesis/chapters/intro.tex"), "intro").unwrap();
        std::fs::create_dir_all(dir.join("archive")).unwrap();
        dir
    }

    #[test]
    fn renames_project_folder() {
        let dir = sandbox("rename");
        let new = rename_dir(&dir.join("thesis"), "tesi-finale").unwrap();
        assert!(Path::new(&new).join("chapters/intro.tex").is_file());
        assert!(!dir.join("thesis").exists());
        assert!(rename_dir(&dir.join("tesi-finale"), "../escape").is_err());
        assert!(
            rename_dir(&dir.join("tesi-finale"), "archive").is_err(),
            "must not overwrite"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn case_only_rename_never_replaces_another_folder() {
        let dir = sandbox("case");
        let case_sensitive = !dir.join("THESIS").exists();
        if case_sensitive {
            std::fs::create_dir(dir.join("Thesis")).unwrap();
            assert!(rename_dir(&dir.join("thesis"), "Thesis").is_err());
            assert!(dir.join("thesis/chapters/intro.tex").is_file());
        } else {
            rename_dir(&dir.join("thesis"), "Thesis").unwrap();
            let names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .collect();
            assert!(names.contains(&"Thesis".into()) && !names.contains(&"thesis".into()));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn checked_rename_updates_the_saved_name_and_waits_for_agents() {
        let dir = sandbox("checked");
        let root = dir.join("thesis");
        let project = Project::open(&root).unwrap();
        rename_checked(None, &root, "untitled").unwrap();
        let root = dir.join("untitled");
        let project_after = Project::open(&root).unwrap();
        assert_eq!(
            project_after.load_settings(),
            None,
            "no settings are invented"
        );
        assert!(
            project.write("main.tex", b"x").await.is_err() && !dir.join("thesis").exists(),
            "an agent on the old path must not recreate the folder"
        );

        std::fs::create_dir_all(root.join(".texcraft")).unwrap();
        std::fs::write(
            root.join(".texcraft/settings.json"),
            r#"{"displayName":"untitled","draft":true}"#,
        )
        .unwrap();
        let compiling = project_after.lock_compiling().await.unwrap();
        assert!(rename_checked(None, &root, "final").is_err(), "compiling");
        drop(compiling);
        let renamed = rename_checked(None, &root, " final ").unwrap();
        let settings = Project::open(&renamed).unwrap().load_settings().unwrap();
        assert_eq!(settings.display_name.as_deref(), Some("final"));
        assert_eq!(settings.draft, Some(true));

        let current = Path::new(&renamed);
        assert!(rename_checked(Some(current), current, "blocked").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moves_project_by_rename_and_by_copy() {
        for force_copy in [false, true] {
            let dir = sandbox(if force_copy { "copy" } else { "move" });
            let new = move_dir(
                &dir.join("thesis"),
                dir.join("archive").to_str().unwrap(),
                force_copy,
            )
            .unwrap();
            assert_eq!(Path::new(&new), dir.join("archive/thesis"));
            assert_eq!(
                std::fs::read_to_string(dir.join("archive/thesis/chapters/intro.tex")).unwrap(),
                "intro"
            );
            assert!(!dir.join("thesis").exists(), "old location must be removed");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn refuses_dangerous_targets() {
        let dir = sandbox("guard");
        let thesis = dir.join("thesis");
        assert!(
            move_dir(&thesis, thesis.join("chapters").to_str().unwrap(), false).is_err(),
            "into itself"
        );
        assert!(
            checked_dir(Some(&thesis), thesis.to_str().unwrap()).is_err(),
            "project is open"
        );
        assert!(checked_dir(None, "/").is_err());
        if let Some(home) = std::env::var_os("HOME") {
            assert!(checked_dir(None, &home.to_string_lossy()).is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
