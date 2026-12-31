use super::{pause, run, BridgeError, Exchange, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Link {
    project_id: String,
    project_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Pull,
    Link,
}

const FOLDER_ERROR: BridgeError = BridgeError::Folder {
    message: "Check that you can read and write this folder.",
};

fn read_link(root: &Path) -> Result<Option<Link>> {
    let path = root.join(".olcli.json");
    check_file(&path)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| BridgeError::Folder {
                message: "The existing .olcli.json is unreadable. Choose another folder.",
            }),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(FOLDER_ERROR),
    }
}

pub(crate) fn linked_id(root: &Path) -> Result<String> {
    Ok(read_link(root)?.ok_or(BridgeError::Unlinked)?.project_id)
}

pub(crate) fn linked_name(root: &Path) -> Option<String> {
    read_link(root).ok().flatten().map(|link| link.project_name)
}

// Never follow a checkout's symlink when reading or updating its metadata.
fn check_file(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err(FOLDER_ERROR),
    }
}

fn ensure_ignores(root: &Path) -> Result<()> {
    let path = root.join(".olignore");
    check_file(&path)?;
    let existing = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(_) => return Err(FOLDER_ERROR),
    };
    let mut extra = String::new();
    for rule in [".texcraft/", ".git/", ".DS_Store"] {
        if !existing.lines().any(|line| line.trim() == rule) {
            extra.push_str(rule);
            extra.push('\n');
        }
    }
    if extra.is_empty() {
        return Ok(());
    }
    if !existing.is_empty() && !existing.ends_with('\n') {
        extra.insert(0, '\n');
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(extra.as_bytes()))
        .map_err(|_| FOLDER_ERROR)
}

fn link_existing(root: &Path, link: &Link) -> Result<()> {
    let existing = read_link(root)?;
    if let Some(current) = &existing {
        if current.project_id != link.project_id {
            return Err(BridgeError::Folder {
                message: "This folder is linked to another Overleaf project.",
            });
        }
    }
    ensure_ignores(root)?;
    if existing.is_none() {
        // No lastPull or manifest: linking establishes no common revision.
        let file = File::create_new(root.join(".olcli.json")).map_err(|_| FOLDER_ERROR)?;
        serde_json::to_writer_pretty(file, link).map_err(|_| FOLDER_ERROR)?;
    }
    Ok(())
}

async fn pull(root: &Path, id: &str, exchange: &Exchange) -> Result<()> {
    if fs::read_dir(root)
        .map_err(|_| FOLDER_ERROR)?
        .next()
        .is_some()
    {
        return Err(BridgeError::Folder {
            message: "Choose an empty folder to download into. To keep an existing copy, use Link instead.",
        });
    }
    let dir = root.to_str().ok_or(FOLDER_ERROR)?;
    run(&["pull", "--", id, dir], None, exchange).await?;
    if !matches!(read_link(root)?, Some(link) if link.project_id == id) {
        return Err(BridgeError::Folder {
            message: "Could not verify the downloaded project's link.",
        });
    }
    ensure_ignores(root)
}

pub(super) async fn download_project(records: &Path, root: &Path, id: &str) -> Result<()> {
    let exchange = Exchange::checkout(records, root, id).await?;
    pull(root, id, &exchange).await
}

#[tauri::command]
pub(crate) async fn overleaf_checkout(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    root: String,
    link: Link,
    action: Action,
) -> Result<()> {
    let root = crate::projects::checked_project_dir(&state, &root).map_err(|_| BridgeError::Folder {
        message: "Choose a project folder other than your home folder or the currently open project.",
    })?;
    match action {
        Action::Pull => {
            download_project(&pause::records_dir(&app)?, &root, &link.project_id).await?;
            tokio::task::spawn_blocking(move || crate::backups::History::open(&app, &root)?.capture(true))
                .await.map_err(|_| FOLDER_ERROR)?.map_err(|_| BridgeError::Folder {
                    message: "Project downloaded, but the initial backup failed. Open the local folder and retry in Version history.",
                })
        }
        Action::Link => tokio::task::spawn_blocking(move || link_existing(&root, &link))
            .await
            .map_err(|_| FOLDER_ERROR)?,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Link {
        Link {
            project_id: "sample-project".into(),
            project_name: "Sample".into(),
        }
    }

    fn folder(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("underleaf-{tag}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn link_preserves_edits_and_reopens_offline() {
        let root = folder("link");
        fs::write(root.join("main.tex"), "local edits").unwrap();
        let ignore = root.join(".olignore");
        fs::write(&ignore, "notes/\r\n.git/").unwrap();
        link_existing(&root, &sample()).unwrap();
        link_existing(&root, &sample()).unwrap();
        assert_eq!(
            fs::read_to_string(ignore).unwrap(),
            "notes/\r\n.git/\n.texcraft/\n.DS_Store\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("main.tex")).unwrap(),
            "local edits"
        );
        let project = texcraft_core::project::Project::open(&root).unwrap();
        assert_eq!(
            crate::project_info(&project)
                .unwrap()
                .overleaf_name
                .as_deref(),
            Some("Sample")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preserves_pull_history_and_rejects_a_different_project() {
        let root = folder("history");
        let meta = root.join(".olcli.json");
        let original = r#"{"projectId":"sample-project","projectName":"Sample","remoteManifest":["main.tex"]}"#;
        fs::write(&meta, original).unwrap();
        link_existing(&root, &sample()).unwrap();
        let other = Link {
            project_id: "other".into(),
            ..sample()
        };
        assert!(link_existing(&root, &other).is_err());
        assert_eq!(fs::read_to_string(&meta).unwrap(), original);
        fs::write(&meta, "broken").unwrap();
        assert!(link_existing(&root, &sample()).is_err());
        assert_eq!(linked_name(&root), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn refuses_to_download_over_existing_files() {
        let root = folder("occupied");
        fs::write(root.join(".hidden"), "keep").unwrap();
        assert!(matches!(
            pull(&root, "sample-project", &Exchange::test()).await,
            Err(BridgeError::Folder { .. })
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_pull_omits_project_and_folder() {
        let error =
            super::super::check_exit(&["pull", "--", "sample-project", "/private"], Some(1))
                .unwrap_err();
        assert_eq!(serde_json::to_value(error).unwrap()["command"], "pull");
    }
}
