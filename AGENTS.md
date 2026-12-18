# Underleaf

Underleaf is a macOS LaTeX editor based on LocalLeaf. Keep local editing,
saving and compilation usable offline. Only write to Overleaf on explicit
user action. Keep Overleaf integration behind the external olcli command.

## Contributions

- Work on one change per branch. Target `jacko-w/underleaf:main` with a draft PR.
- Use conventional commits and PR titles with a lowercase imperative subject
  under 72 characters. Leave review and squash merging to the maintainer.
- Include `Co-authored-by: Codex <codex@openai.com>` on Codex-assisted commits.
- Keep diffs focused. Preserve LocalLeaf's MIT notice and upstream credits.
  Only add dependencies licensed under MIT, Apache-2.0 or BSD.
- Treat commits, PRs, screenshots and CI logs as public. Use synthetic fixtures.
  Keep credentials, emails, project IDs and manuscript text out of Git.
- Verify CLI options and output against the installed version before changing
  parsers. Add tests for changed behavior.

## Before opening or updating a PR

Run from the repository root with stable Rust and Node 22.

```sh
(cd desktop && npm ci && npm test && npm run build)
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

The frontend build includes type checking. Report any checks you could not run.
