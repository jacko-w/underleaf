# olcli 1.3.0

The help dump and signed-out status came from the installed CLI. For the
signed-in examples, the CLI ran with a synthetic client returning one
project, one thread and one tracked insertion. The config path and masked
cookie are placeholders. No live account data is required by the tests.

- `olcli auth status --json` exits 0 when signed in and 4 when signed out.
- `olcli list --json` returns a project array.
- `olcli comments list --context 2 --changes --json` reads the linked project
  in the working directory and returns both arrays, even when empty.

Keep real responses outside the repository. Check the installed CLI's types
and output before refreshing these examples.
