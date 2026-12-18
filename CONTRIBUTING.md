# Contributing to Underleaf

Thanks for your interest! Bug reports, ideas and pull requests are welcome.

## Reporting a problem

Please [open an issue](https://github.com/jacko-w/underleaf/issues) with:

- your OS and Underleaf version (*Underleaf → About*);
- your TeX distribution and the engine selected (*Settings → Compiler* lists what was detected);
- for compile problems, a minimal `.tex` file that reproduces it and the raw log (*Logs → View raw logs*). If the project compiles on Overleaf, mention the compiler it uses there.

## Development setup

See [Building from source](README.md#building-from-source). In short:

```sh
cd desktop && npm install && npm run app
```

`npm run app` starts Vite and the Tauri app with hot reload for the UI; Rust changes trigger a rebuild.

## Before opening a pull request

```sh
cargo test --workspace
cd desktop && npm test && npm run typecheck
```

For UI changes, also run the WebKit smoke test and look at the screenshots in `desktop/e2e/screenshots`:

```sh
npm run dev &
node e2e/ui-smoke.mjs                          # bundled fixture project
node e2e/ui-smoke.mjs <project-folder> <out>   # or your own project
```

Guidelines:

- Keep editing, saving and compilation usable offline.
- Use the external olcli command for Overleaf integration. Only write to Overleaf on explicit user action.
- Never reimplement TeX: call the engines and tools installed on the system.
- Any path that comes from the UI or from an agent must go through `Project::resolve`.
- Match the style of the surrounding code; add tests for parser and file-system logic.

By contributing you agree that your contributions are licensed under the [MIT License](LICENSE).
