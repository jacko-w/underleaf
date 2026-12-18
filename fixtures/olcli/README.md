# olcli 1.3.0

The help dump and signed-out status came from the installed CLI. For the
signed-in examples, the CLI ran with a synthetic client returning one
project, one thread and one tracked insertion. The config path and masked
cookie are placeholders. No live account data is required by the tests.

- `olcli auth status --json` exits 0 when signed in and 4 when signed out.
- `olcli list --json` returns a project array.
- `olcli comments list --context 2 --changes --json` reads the linked project
  in the working directory and returns both arrays, even when empty.

- `olcli diff --name-only` prints a status, two spaces and a relative path.
  A is local only, D is remote only and M is modified. The summary reports
  the number of differing files. A clean comparison reports no differences
  and the time of the remote fetch.
- `olcli edit --dry-run --json --create --from <copy> -- <file> <project>`
  reports projectId, path, version, changed and willCreate. A matching copy
  reports changed=false. For a new document version is null.
- Verified the CLI with a synthetic client for an existing edit, new file,
  remote download, repeat comparison and a comment on the newly sent text.

Keep real responses outside the repository. Check the installed CLI's types
and output before refreshing these examples.
