# Sync with Overleaf

Use **Open from Overleaf** to download a project into an empty folder with [olcli](https://github.com/aloth/olcli) installed and signed in. This integration was tested with olcli 1.3.0. Git setup is unnecessary.

1. Edit normally. Saving, compiling and returning to the window never send document changes.
2. Press **Sync** or **⇧⌘S**. Review the proposed changes for each file. Choose **Overleaf** or **This Mac** to see what the final text would change on that side.
3. Select the files to include. New documents and files missing locally start unchecked. Tick a remote-only document to download it. Sync never deletes files.
4. Choose **Review sync**, check the destinations and press **Confirm sync**. To comment on new text, wait for verification and select the passage again.

## Concurrent edits

The editor compares each side with the last common text. Independent changes appear together. For each overlap, choose **Use local**, **Use Overleaf** or edit the resolution directly. **Save draft and close** keeps the comparison on this Mac. Reopen Sync to work offline. Compare again before sending anything.

![Resolving a text conflict](screenshots/sync-conflict.png)

Underleaf saves a local version before applying changes. It verifies each document separately. A connection failure can leave earlier files synced. Use **Compare again** to check what reached Overleaf. Nothing retries automatically. Restoring a local version never reverses edits online.

## Files that need separate handling

- A manually linked folder may have no common version. Use **Download a fresh project…** and bring your edits across from the original folder.
- Text sync supports UTF-8 TeX sources, bibliographies, styles, classes, TikZ, Markdown, plain text and CSV files up to 2 MiB. Existing documents require a verified Overleaf editing version. The editor sends text edits through the collaboration channel and never falls back to replacing an existing document with an upload.
- Binary files are skipped. Use **Save Overleaf copy…** to inspect a remote figure separately. A file missing on Overleaf after a previous download stays on your Mac.
