# Version history

Open **Version history** and pick a date. Select a file to see what restoring would change. Red lines would disappear and green lines would return. Binary files and large changes may show only the file action. The saved review below the comparison shows the comments, replies and tracked changes available at the displayed review time.

**Restore this version** lists every file that would be added, replaced or removed. After you confirm, the app saves your current work as **Before restore**, applies the selected files locally and reopens the project. If the files changed since the preview, compare again. To undo a restore, select **Before restore** and restore that version.

Restoring leaves the Overleaf link, online project and latest cached review alone. Historical comments stay in version history. Open **Review** while connected to refresh the cache. If the connection fails, the most recent successful refresh stays available read-only.

**Export a copy…** is optional. Choose a destination outside the project to get a separate, unlinked project with any saved review in a readable `review.json` beside it.

## What gets saved

The app checks saved files on open and every five minutes while a project is open. **Save version now** saves pending edits first. It keeps the latest 20 changed versions plus the most recent verified Overleaf download or full sync. Each version is a complete copy of the included files, so large figures can take up space. Hidden entries, symlinks, build directories, dependency folders and common key and credential files are skipped. Keep secrets outside your project.

## Recovery without the app

On macOS, use Finder's **Go to Folder** with `~/Library/Application Support/io.github.jacko-w.underleaf/backups/`. Projects with history from earlier builds continue using `~/Library/Application Support/me.aliperti.texcraft/backups/` in place, including cached reviews and pending sync drafts. Each project folder here has a separate history keyed by its original path and Overleaf link. Moving, renaming or relinking a project starts a new history. Earlier versions remain here.

Look inside the numbered folders for `snapshot.json` (file list and dates in Unix milliseconds) and copy the matching `project` folder somewhere safe. The files are readable even if the app or Overleaf is unavailable. Local backups and cached reviews persist after sign-out. Use a separate disk or backup service for protection against losing the Mac.
