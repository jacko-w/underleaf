# Sync with Overleaf

Use **Open from Overleaf** to download a project into an empty folder with [olcli](https://github.com/aloth/olcli) installed and signed in. This integration was tested with olcli 1.3.0. Git setup is unnecessary.

1. Edit normally. Saving, compiling and returning to the window never send document changes.
2. Press **Sync** or **⇧⌘S**. The panel lists the files that differ under **Choose a version**, **To Overleaf** and **From Overleaf**. Click a file to compare it.
3. Untick a file to leave it out. New documents and files missing on this Mac start unticked. Sync never deletes files.
4. Press **Sync … files**. Check what goes to Overleaf and what comes to this Mac, then confirm. Underleaf compares both copies once more and sends nothing if a chosen file has changed. To comment on new text, wait for the sync to finish and select the passage again.

## Concurrent edits

Each side is compared with the last common text. Independent changes are combined. For each overlap, choose **Use Overleaf’s**, **Use yours** or **Edit together**. Your choices are saved on this Mac as you make them, and are there when you reopen Sync, also offline. They can only be sent after a new comparison.

Underleaf saves a local version before applying changes. It verifies each document separately. A connection failure can leave earlier files synced. Use **Try again** to compare and see what reached Overleaf. No write is retried automatically. Restoring a local version never reverses edits online.

## Incognito

**Incognito** keeps a linked project on this Mac. While the title says **Local only**, nothing is sent to or read from Overleaf. Turning it off sends nothing.

**Sync** then shows how long it has been on. There you can schedule one sync for a named time, which also sends edits made until then, cancel it, or see why it stopped. New files, figures and conflicts always wait for you. **Turn off and sync…** ends Incognito and opens the usual list, which you confirm as above.

## Files that need separate handling

- A manually linked folder may have no common version. Use **Download a fresh project…** and bring your edits across from the original folder.
- Text sync supports UTF-8 TeX sources, bibliographies, styles, classes, TikZ, Markdown, plain text and CSV files up to 2 MiB. Existing documents require a verified Overleaf editing version. The editor sends text edits through the collaboration channel and never falls back to replacing an existing document with an upload.
- Binary files are skipped. Use **Save Overleaf copy…** to inspect a remote figure separately. A file missing on Overleaf after a previous download stays on your Mac.
