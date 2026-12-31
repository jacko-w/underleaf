use super::{checkout::linked_id, pause, run, AppState, BridgeError, Exchange, Result};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum ReviewAction {
    Add {
        path: String,
        text: String,
        position: usize,
        body: String,
    },
    Reply {
        id: String,
        body: String,
    },
    Resolve {
        id: String,
    },
    Reopen {
        id: String,
    },
    Accept {
        id: String,
    },
    Reject {
        id: String,
    },
}

// CodeMirror counts UTF-16 units. olcli --text counts non-overlapping matches
// from one, and checks that the selected text exists again during the write.
fn occurrence(source: &str, text: &str, position: usize) -> Result<usize> {
    if text.trim().is_empty() {
        return Err(BridgeError::SelectionMismatch);
    }
    let mut offset = 0;
    let mut previous = 0;
    for (index, (start, _)) in source.match_indices(text).enumerate() {
        offset += source[previous..start].encode_utf16().count();
        if offset == position {
            return Ok(index + 1);
        }
        previous = start;
    }
    Err(BridgeError::SelectionMismatch)
}

async fn apply(
    root: &Path,
    project_id: &str,
    action: ReviewAction,
    exchange: &Exchange,
) -> Result<()> {
    if linked_id(root)? != project_id {
        return Err(BridgeError::Unlinked);
    }
    let (selection, number);
    let args: &[&str] = match &action {
        ReviewAction::Add {
            path,
            text,
            position,
            body,
        } => {
            let args = ["download", "--output", "-", "--", path];
            let bytes = run(&args, Some(root), exchange).await?;
            let source = String::from_utf8(bytes).map_err(|_| BridgeError::SelectionMismatch)?;
            let n = occurrence(&source.replace("\r\n", "\n"), text, *position)?;
            if linked_id(root)? != project_id {
                return Err(BridgeError::Unlinked);
            }
            selection = format!("--text={text}");
            number = n.to_string();
            &[
                "comments",
                "add",
                "--json",
                &selection,
                "--occurrence",
                &number,
                "--",
                path,
                body,
            ]
        }
        ReviewAction::Reply { id, body } => &["comments", "reply", "--json", "--", id, body],
        ReviewAction::Resolve { id } => &["comments", "resolve", "--json", "--", id],
        ReviewAction::Reopen { id } => &["comments", "reopen", "--json", "--", id],
        ReviewAction::Accept { id } => &["changes", "accept", "--json", "--", id],
        ReviewAction::Reject { id } => &["changes", "reject", "--json", "--yes", "--", id],
    };
    run(args, Some(root), exchange).await?;
    Ok(())
}

pub(super) async fn review_action(
    records: &Path,
    root: &Path,
    project_id: &str,
    action: ReviewAction,
) -> Result<()> {
    let exchange = Exchange::project(records, root).await?;
    apply(root, project_id, action, &exchange).await
}

#[tauri::command]
pub(crate) async fn overleaf_review_action(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    project_id: String,
    action: ReviewAction,
) -> Result<()> {
    let root = state.open_root().ok_or(BridgeError::NoProject)?;
    review_action(&pause::records_dir(&app)?, &root, &project_id, action).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_selected_occurrence_in_editor_units() {
        assert_eq!(occurrence("sky 𝛼 sky", "sky", 7).unwrap(), 2);
        assert_eq!(occurrence("one\ntwo", "one\ntwo", 0).unwrap(), 1);
        assert!(occurrence("sky blue", "sky", 1).is_err());
        assert!(occurrence("sky blue", " ", 3).is_err());
        assert!(occurrence("aaa", "aa", 1).is_err());
    }

    #[test]
    fn failures_omit_private_arguments() {
        for args in [
            &[
                "comments",
                "add",
                "--text=private",
                "--",
                "private",
                "private",
            ][..],
            &["comments", "reply", "--", "private", "private"],
            &["changes", "reject", "--yes", "--", "private"],
            &["download", "--output", "-", "--", "private"],
        ] {
            let error = super::super::check_exit(args, Some(1)).unwrap_err();
            assert!(!serde_json::to_string(&error).unwrap().contains("private"));
        }
    }
}
