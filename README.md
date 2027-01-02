<div align="center">

<img src="desktop/src-tauri/icons/128x128@2x.png" width="96" alt="Underleaf logo" />

# Underleaf

**A local-first LaTeX editor for macOS with optional Overleaf sync.**

Write, compile and recover earlier versions offline. Review comments and compare changes before sending edits to Overleaf.

[Install](#installation) ·
[Features](#features) ·
[AI agents (MCP)](docs/MCP.md) ·
[Build from source](#building-from-source) ·
[Architecture](docs/ARCHITECTURE.md)

<img src="docs/screenshots/synctex.png" alt="Underleaf editor with the PDF preview and a SyncTeX highlight" />

</div>

## Features

| | |
|---|---|
| **Editor** | CodeMirror 6 with LaTeX highlighting, autocompletion for commands, environments, `\ref` labels, `\cite` keys (from your `.bib` files), `\includegraphics` and `\input` paths; Vim and Emacs keybindings; five editor themes; local Geist Mono with a bundled JetBrains Mono fallback. |
| **[Layers](docs/screenshots/layers.png)** | Choose Layers in the toolbar to open Files, Review and PDF around a fixed-width editor. Use Make room to rearrange panels and ⇧Esc to clear them. Open the three-dot menu and choose Classic to return. |
| **PDF preview** | PDF.js with continuous scroll, zoom, fit width/page, page navigation, selectable text and download. |
| **SyncTeX** | Jump from the cursor to the PDF and back (arrows on the divider, double-click in the PDF, or <kbd>⌥⌘→</kbd>/<kbd>⌥⌘←</kbd>). |
| **Logs** | Errors, warnings and bad boxes as clickable cards that open the right file at the right line, with hints for common local issues (wrong engine for `fontspec`, missing fonts, files renamed by the OS). |
| **Compile options** | Engine choice, auto-compile, fast draft mode, stop-on-first-error, recompile from scratch. The engine a preamble needs is detected on first open. |
| **Projects** | Dashboard with search; per-project menu to open, rename, move (also across disks), reveal in Finder/Explorer, or move to the Trash. Per-project settings (main document, compiler, options) are stored in the project itself. |
| **Files** | New file/folder, upload (or drag from Finder), rename, delete, drag-and-drop between folders, file outline of `\section`s. |
| **Writing tools** | Open **Insert…** from the project menu, or pick a tool from the **Insert** menu: symbols, equations with a live preview, citations, figures, cross-references and tables. Each inserts at the caret as one undo step, keeps your draft while you look elsewhere, and works offline. |
| **Menu bar** | Native menus with standard shortcuts: File, Edit, **Insert** (sections, lists, figures, tables, equations, citations…), View (layouts, panels, font size, theme), Project (compile, engine, SyncTeX, word count). |
| **Local-first** | Autosave to disk (also right before quitting), live reload when files change outside the app (another editor, `git pull`, an AI agent), and a prompt instead of a silent overwrite when a file changes on disk while you have unsaved edits. |
| **Accessibility** | Keyboard-navigable menus and dialogs, light and dark themes, adjustable editor font and size, optional system spell checking. |

<table>
  <tr>
    <td><img src="docs/screenshots/logs.png" alt="Clickable compile errors and warnings" /></td>
    <td><img src="docs/screenshots/autocomplete.png" alt="Autocompletion of \ref labels" /></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/editor-light.png" alt="Light theme" /></td>
    <td><img src="docs/screenshots/projects.png" alt="Project dashboard with the actions menu" /></td>
  </tr>
</table>

## Installation

On macOS, install Xcode Command Line Tools, stable [Rust](https://rustup.rs/), [Node.js 22](https://nodejs.org/) and a TeX distribution. Then run

```sh
git clone https://github.com/jacko-w/underleaf.git
cd underleaf
./scripts/install.sh
```

The script builds a release for this Mac and signs it locally. It installs in `/Applications` when writable, or `~/Applications` for a standard account. An existing installation in `~/Applications` stays there on updates. Open **Underleaf** in Finder. To update, quit the app, pull the latest changes and rerun the script.

If you used an earlier build, you may need to reopen your project folder and set global preferences again. Existing [version history](docs/backups.md) stays in place. Update any MCP configuration that points to the old executable.

For Overleaf projects, install [olcli](https://github.com/aloth/olcli) separately with `npm install -g @aloth/olcli` and sign in with `olcli auth --browser`. Local projects work without it.

### You also need a TeX distribution

Underleaf does not bundle TeX; it uses the one on your system.

| System | Recommended |
|---|---|
| macOS | [MacTeX](https://tug.org/mactex/) (full), or `brew install --cask mactex-no-gui` |
| Windows | [TeX Live](https://tug.org/texlive/windows.html) or [MiKTeX](https://miktex.org/) |
| Linux | `sudo apt install texlive-full` (Debian/Ubuntu) or `sudo dnf install texlive-scheme-full` (Fedora) |
| Any | [Tectonic](https://tectonic-typesetting.github.io/) (`brew install tectonic`), a self-contained engine that downloads packages on demand |

SyncTeX navigation uses the `synctex` command that ships with TeX Live and MiKTeX. *Settings → Compiler* shows which engines Underleaf found.

> [!TIP]
> **Coming from Overleaf?** Download your project as a ZIP, unzip it and open the folder. If it doesn't compile, check *Project → Compiler* (Overleaf projects using `fontspec` usually need XeLaTeX or LuaLaTeX) and that the fonts the document uses are installed. The logs explain both cases.

## Usage

1. **New Project** creates a folder with a `main.tex`; **Open Folder…** (<kbd>⌘O</kbd>) opens any existing LaTeX project.
2. Write in the editor: files save automatically to disk.
3. Press **Recompile** (<kbd>⌘↵</kbd>, or <kbd>Ctrl+Enter</kbd> on Windows/Linux). Build output goes to a hidden `.texcraft/build/` folder inside the project, so your sources stay clean (add `.texcraft/` to your `.gitignore`).
4. Click an error in **Logs** to jump to it; use the SyncTeX arrows to move between code and PDF.
5. Open **Version history** to compare changes, read saved comments and restore an earlier version. [Local recovery and offline review](docs/backups.md) explains what stays on disk.
6. In a linked project, use **Sync** (<kbd>⇧⌘S</kbd>) to [compare and sync text with Overleaf](docs/sync.md). Download PDF now uses <kbd>⇧⌘D</kbd>.

The main document is detected automatically (`main.tex`, or the first root file with `\documentclass`); change it with *Project → Set Current File as Main Document* or in *Settings → Compiler*. These per-project choices are saved in `.texcraft/settings.json`, where the MCP server reads them too. The full shortcut list is in *Help → Keyboard Shortcuts*.

<details>
<summary><b>Keyboard shortcuts</b> (macOS; use Ctrl instead of ⌘ elsewhere)</summary>

| Action | Shortcut |
|---|---|
| Recompile / Save and recompile | <kbd>⌘↵</kbd> / <kbd>⌘S</kbd> |
| Recompile from scratch | <kbd>⇧⌘↵</kbd> |
| Go to location in PDF / in code | <kbd>⌥⌘→</kbd> / <kbd>⌥⌘←</kbd> |
| Bold / Italic / Toggle comment | <kbd>⌘B</kbd> / <kbd>⌘I</kbd> / <kbd>⌘/</kbd> |
| Find / Find and replace / Go to line | <kbd>⌘F</kbd> / <kbd>⌥⌘F</kbd> / <kbd>⌘L</kbd> |
| Insert section / subsection / equation / link | <kbd>⌥⌘1</kbd> / <kbd>⌥⌘2</kbd> / <kbd>⌥⌘E</kbd> / <kbd>⌘K</kbd> |
| Layout: editor & PDF / editor / PDF | <kbd>⌘1</kbd> / <kbd>⌘2</kbd> / <kbd>⌘3</kbd> |
| File tree / Outline / Logs | <kbd>⌥⌘B</kbd> / <kbd>⇧⌘O</kbd> / <kbd>⇧⌘L</kbd> |
| Editor font size | <kbd>⌘=</kbd> / <kbd>⌘-</kbd> / <kbd>⌘0</kbd> |
| New file / New project / Open folder | <kbd>⌘N</kbd> / <kbd>⇧⌘N</kbd> / <kbd>⌘O</kbd> |
| Settings | <kbd>⌘,</kbd> |

</details>

## AI agents (MCP)

Underleaf exposes a project to AI agents through the Model Context Protocol, with four tools: `compile_tex`, `read_project_file`, `write_project_file` and `list_available_engines`. The agent works on the same files and settings as the editor: `compile_tex` with no arguments builds your main document with the compiler you chose, and its compilations take turns with yours. Files inside `.git/` are off limits. With Claude Code, for example:

```sh
claude mcp add underleaf -- /Applications/Underleaf.app/Contents/MacOS/underleaf --mcp --root ~/Documents/thesis
```

The exact command for the open project is in *Help → Connect an AI Agent*. Edits made by the agent appear in the editor immediately, and the PDF refreshes when the agent recompiles. See **[docs/MCP.md](docs/MCP.md)** for the tool reference and setup for other clients.

## Building from source

Requirements: [Rust](https://rustup.rs/) (stable), [Node.js](https://nodejs.org/) 22, a TeX distribution, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS (Xcode Command Line Tools on macOS, WebView2 and MSVC on Windows, `webkit2gtk-4.1` on Linux).

```sh
git clone https://github.com/jacko-w/underleaf.git
cd underleaf

# Standalone CLI / MCP server
cargo build --release -p texcraft-core
./target/release/texcraft-core            # system check: lists detected TeX engines
./target/release/texcraft-core --mcp      # MCP server on stdio for the current folder

# Desktop app
cd desktop
npm ci
npm run app                               # development (tauri dev)
npm run app -- -- ~/Documents/thesis      # development, opening a project directly
npm run app:build                         # installers in target/release/bundle/
npx tauri build --target universal-apple-darwin   # universal macOS build
```

### Tests

```sh
cargo test --workspace                    # log parser, project sandbox, SyncTeX, folder moves
cd desktop && npm test                    # LaTeX source analysis
npm run typecheck
npm run dev &                             # UI smoke test in WebKit (bundled fixture project),
node e2e/ui-smoke.mjs                     # screenshots in desktop/e2e/screenshots
```

The [release workflow](.github/workflows/release.yml) builds and attaches the macOS, Windows and Linux packages whenever a GitHub release is published.

## Project layout

```
underleaf/
├── src/                    texcraft-core: library + CLI
│   ├── compiler.rs         runs TeX engines, bibtex/biber, reruns; parses logs
│   ├── project.rs          sandboxed file access inside a project folder
│   ├── synctex.rs          source ↔ PDF lookups via the synctex CLI
│   └── mcp_server.rs       MCP server (JSON-RPC 2.0 over stdio)
├── desktop/                Underleaf desktop app
│   ├── src/                Vue 3 + TypeScript + Tailwind UI (CodeMirror 6, PDF.js)
│   ├── src-tauri/          Tauri v2 backend: IPC commands, menu bar, file watcher
│   └── e2e/ui-smoke.mjs    WebKit UI smoke test
├── examples/smoke.rs       compiles a project and exercises SyncTeX
└── docs/                   MCP reference, architecture, screenshots
```

More detail in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Roadmap

See the [roadmap](ROADMAP.md) for the editor redesign, performance work and longer-term ideas.

## Limitations

Underleaf edits local files. Overleaf integration uses [olcli](https://github.com/aloth/olcli) for explicit sync and review. Live co-editing and rich-text editing are unavailable. Binary files and deletions require separate handling.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

Underleaf is based on [LocalLeaf by leoaliperti](https://github.com/leoaliperti/LocalLeaf) and retains its [MIT License](LICENSE). Overleaf integration uses the separately installed [aloth/olcli](https://github.com/aloth/olcli). The planned optional window treatment uses [hkandala/tauri-plugin-liquid-glass](https://github.com/hkandala/tauri-plugin-liquid-glass).

Underleaf is an unofficial project and is not affiliated with or endorsed by Overleaf.

Built with [Tauri](https://tauri.app), [Vue](https://vuejs.org), [CodeMirror](https://codemirror.net), [PDF.js](https://mozilla.github.io/pdf.js/) (its text-layer stylesheet is included under the Apache-2.0 license), [Material Symbols](https://fonts.google.com/icons) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/).
