# Local recovery and offline review

Open **Backups** in the editor. Pick a date, check the file list and choose **Restore a copy…**. Select a parent folder outside the working project. Open the new `Recovered-…/project` folder to edit or compile. Recovery leaves your working files and Overleaf untouched.

The app checks saved files on open and every five minutes while a project is open. **Back up now** saves pending edits first. It keeps the latest 20 changed versions plus the most recent Overleaf download made with this feature. Each version is a complete copy of the included files, so large figures can take up space. Hidden entries, symlinks, build directories, dependency folders and common key and credential files are skipped. Keep secrets outside your project.

Open **Review** while connected to save a local copy of comments, replies and tracked changes. A failed refresh leaves that copy available read-only, with its own refresh time. If a passage can no longer be located, you can still read the quotation. Backups include the latest available review in a separate `review.json` alongside the project. Restoring never relinks the copy or posts comments.

## Recovery without the app

On macOS, use Finder's **Go to Folder** with `~/Library/Application Support/me.aliperti.texcraft/backups/`. Each project folder here has a separate history keyed by its original path and Overleaf link. Moving, renaming or relinking a project starts a new history. Earlier versions remain here.

Look inside the numbered folders for `snapshot.json` (file list and dates in Unix milliseconds) and copy the matching `project` folder somewhere safe. The files are readable even if the app or Overleaf is unavailable. Local backups and cached reviews persist after sign-out. Use a separate disk or backup service for protection against losing the Mac.
