// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Underleaf desktop: an Overleaf-style UI on top of `texcraft-core`.
//!
//! The same executable doubles as an MCP server (`--mcp [--root DIR]`), so an AI agent
//! can drive the very project that is open in the editor. Edits the agent makes are
//! picked up by the file watcher and pushed to the UI as events.

mod ai;
mod backups;
#[cfg(target_os = "macos")]
mod browser;
mod export;
mod glass;
mod menu;
mod overleaf_bridge;
mod projects;
mod visibility;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use texcraft_core::compiler::{self, CompileOptions, TeXEngine};
use texcraft_core::project::{FileNode, Project, ProjectSettings};
use texcraft_core::{synctex, DEFAULT_OUTPUT_DIR};

pub(crate) type CmdResult<T> = Result<T, String>;

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn anyhow_err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

struct OpenProject {
    project: Project,
    _watcher: Option<RecommendedWatcher>,
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Default)]
pub(crate) struct AppState {
    /// Set once the UI has saved everything and allowed the app to quit.
    exit_allowed: AtomicBool,
    /// Bumped by every quit request, and when the UI needs the user before it can quit.
    exit_request: AtomicU64,
    open: RwLock<Option<OpenProject>>,
    compile_lock: tokio::sync::Mutex<()>,
    compiling: Arc<AtomicBool>,
    last_compile_finished_ms: Arc<AtomicU64>,
}

impl AppState {
    /// Root of the project currently open in the editor, if any.
    pub(crate) fn open_root(&self) -> Option<PathBuf> {
        self.open
            .read()
            .ok()?
            .as_ref()
            .map(|o| o.project.root().to_path_buf())
    }

    fn project(&self) -> CmdResult<Project> {
        self.open
            .read()
            .map_err(err)?
            .as_ref()
            .map(|o| o.project.clone())
            .ok_or_else(|| "no project is open".to_string())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectInfo {
    root: String,
    name: String,
    main_document: Option<String>,
    overleaf_name: Option<String>,
    /// Saved per-project settings (`.texcraft/settings.json`), if any.
    settings: Option<ProjectSettings>,
    tree: Vec<FileNode>,
    /// Command line an MCP client can use to drive this project.
    mcp_command: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EngineInfo {
    engine: TeXEngine,
    installed: bool,
    path: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncTexSource {
    file: String,
    line: u32,
}

#[derive(Deserialize)]
struct ImportSource {
    path: String,
}

// ---------------------------------------------------------------------------
// Project lifecycle
// ---------------------------------------------------------------------------

/// Opens a project: scans it off the UI thread and starts watching it.
async fn open_project_at(
    app: AppHandle,
    state: &AppState,
    path: PathBuf,
) -> CmdResult<ProjectInfo> {
    let (project, info) =
        tokio::task::spawn_blocking(move || -> CmdResult<(Project, ProjectInfo)> {
            let project = Project::open(&path).map_err(anyhow_err)?;
            let info = project_info(&project)?;
            Ok((project, info))
        })
        .await
        .map_err(err)??;
    let watch_root = project.root().to_path_buf();
    let watch_app = app.clone();
    let watch_compiling = state.compiling.clone();
    let watch_last_compile = state.last_compile_finished_ms.clone();
    let watcher = tokio::task::spawn_blocking(move || {
        match start_watcher(watch_app, watch_root, watch_compiling, watch_last_compile) {
            Ok(w) => Some(w),
            Err(e) => {
                tracing::warn!("file watcher unavailable: {e}");
                None
            }
        }
    })
    .await
    .map_err(err)?;
    let previous = {
        let mut slot = state.open.write().map_err(err)?;
        slot.replace(OpenProject {
            project,
            _watcher: watcher,
        })
    };
    ai::clear();
    if let Some(old) = previous {
        let _ = tokio::task::spawn_blocking(move || drop(old)).await;
    }
    Ok(info)
}

#[tauri::command]
async fn open_project(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<ProjectInfo> {
    open_project_at(app, &state, PathBuf::from(path)).await
}

#[tauri::command]
async fn create_project(
    app: AppHandle,
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> CmdResult<ProjectInfo> {
    let name = name.trim().to_string();
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err("invalid project name".into());
    }
    let dir = Path::new(&parent).join(&name);
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }
    tokio::fs::create_dir_all(&dir).await.map_err(err)?;
    let title = name.replace(['\\', '{', '}', '%', '#', '&', '$', '_', '^', '~'], " ");
    let template = format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\n\
         \\title{{{title}}}\n\\author{{}}\n\\date{{\\today}}\n\n\\begin{{document}}\n\n\\maketitle\n\n\
         \\section{{Introduction}}\n\nYour text here.\n\n\\end{{document}}\n"
    );
    tokio::fs::write(dir.join("main.tex"), template)
        .await
        .map_err(err)?;
    open_project_at(app, &state, dir).await
}

/// Renames the folder of the open project (and reopens it at the new path).
#[tauri::command]
async fn rename_open_project(
    app: AppHandle,
    state: State<'_, AppState>,
    new_name: String,
) -> CmdResult<ProjectInfo> {
    if state.compiling.load(Ordering::SeqCst) {
        return Err("wait for the compilation to finish before renaming the project".into());
    }
    let old_root = state.project()?.root().to_path_buf();
    // Stop watching before the folder moves, dropping the watcher outside the write lock. The
    // project itself stays open until it is replaced, so a failure never leaves the UI without one.
    let watcher = state
        .open
        .write()
        .map_err(err)?
        .as_mut()
        .and_then(|open| open._watcher.take());
    let from = old_root.clone();
    let renamed = tokio::task::spawn_blocking(move || {
        drop(watcher);
        projects::rename_checked(None, &from, &new_name)
    })
    .await
    .map_err(err)?;
    let error = match renamed {
        Ok(new_root) => {
            let new_root = PathBuf::from(new_root);
            match open_project_at(app.clone(), &state, new_root.clone()).await {
                Ok(info) => return Ok(info),
                Err(e) => {
                    let back = old_root.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Some(name) = back.file_name().and_then(|n| n.to_str()) {
                            if let Err(error) = projects::rename_checked(None, &new_root, name) {
                                tracing::warn!("cannot undo project rename: {error}");
                            }
                        }
                    })
                    .await;
                    e
                }
            }
        }
        Err(e) => e,
    };
    // Reopen the project where it was, which also starts watching it again.
    if let Err(e) = open_project_at(app, &state, old_root).await {
        tracing::warn!("cannot reopen the project after a failed rename: {e}");
    }
    Err(error)
}

#[tauri::command]
async fn close_project(state: State<'_, AppState>) -> CmdResult<()> {
    let previous = state.open.write().map_err(err)?.take();
    ai::clear();
    if let Some(old) = previous {
        let _ = tokio::task::spawn_blocking(move || drop(old)).await;
    }
    Ok(())
}

#[tauri::command]
async fn get_tree(state: State<'_, AppState>) -> CmdResult<Vec<FileNode>> {
    let project = state.project()?;
    tokio::task::spawn_blocking(move || project.tree(&[]).map_err(anyhow_err))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn save_project_settings(
    state: State<'_, AppState>,
    settings: ProjectSettings,
) -> CmdResult<()> {
    state
        .project()?
        .save_settings(&settings)
        .await
        .map_err(anyhow_err)
}

fn project_info(project: &Project) -> CmdResult<ProjectInfo> {
    let root = project.root();
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "texcraft-core".into());
    let settings = project.load_settings();
    Ok(ProjectInfo {
        root: root.to_string_lossy().into_owned(),
        name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Project".into()),
        main_document: project.main_document_from(settings.as_ref()),
        overleaf_name: overleaf_bridge::checkout::linked_name(root),
        settings,
        tree: project.tree(&[]).map_err(anyhow_err)?,
        mcp_command: vec![
            exe,
            "--mcp".into(),
            "--root".into(),
            root.to_string_lossy().into_owned(),
        ],
    })
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

#[tauri::command]
async fn read_project_file(state: State<'_, AppState>, path: String) -> CmdResult<String> {
    state.project()?.read_text(&path).await.map_err(anyhow_err)
}

#[tauri::command]
async fn read_binary_file(
    state: State<'_, AppState>,
    path: String,
) -> CmdResult<tauri::ipc::Response> {
    let bytes = state
        .project()?
        .read_bytes(&path)
        .await
        .map_err(anyhow_err)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn write_project_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> CmdResult<()> {
    state
        .project()?
        .write(&path, content.as_bytes())
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
async fn create_file(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    state
        .project()?
        .create_file(&path)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
async fn create_folder(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    state.project()?.create_dir(&path).await.map_err(anyhow_err)
}

#[tauri::command]
async fn rename_path(state: State<'_, AppState>, from: String, to: String) -> CmdResult<()> {
    state
        .project()?
        .rename(&from, &to)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
async fn delete_path(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    state.project()?.delete(&path).await.map_err(anyhow_err)
}

/// Copies files chosen by the user (dialog or drag & drop) into `target_dir`.
/// Existing files are only replaced when `overwrite` is true (the UI asks first).
#[tauri::command]
async fn import_files(
    state: State<'_, AppState>,
    target_dir: String,
    sources: Vec<ImportSource>,
    overwrite: Option<bool>,
) -> CmdResult<Vec<String>> {
    let project = state.project()?;
    let mut imported = Vec::new();
    for src in sources {
        let src_path = PathBuf::from(&src.path);
        let name = src_path
            .file_name()
            .ok_or_else(|| format!("invalid file {}", src.path))?
            .to_string_lossy()
            .into_owned();
        if src_path.is_dir() {
            return Err(format!("{name} is a folder; only files can be uploaded"));
        }
        let rel = if target_dir.is_empty() {
            name
        } else {
            format!("{target_dir}/{name}")
        };
        if !overwrite.unwrap_or(false) && project.resolve(&rel).map_err(anyhow_err)?.exists() {
            return Err(format!("{rel} already exists"));
        }
        let bytes = tokio::fs::read(&src_path).await.map_err(err)?;
        project.write(&rel, &bytes).await.map_err(anyhow_err)?;
        imported.push(rel);
    }
    Ok(imported)
}

/// Copies a project file (typically the output PDF) to a location chosen by the user.
#[tauri::command]
async fn export_file(
    state: State<'_, AppState>,
    path: String,
    destination: String,
) -> CmdResult<()> {
    let src = state.project()?.resolve(&path).map_err(anyhow_err)?;
    // Write only the contents into a brand-new file. `fs::copy` would also carry over
    // macOS file flags, and build output inside the hidden `.texcraft` folder is flagged
    // `hidden`, which made exported PDFs invisible in Finder. Removing an existing file
    // first matters too: overwriting it in place would keep its old flags.
    match tokio::fs::remove_file(&destination).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(err(e)),
    }
    let mut reader = tokio::fs::File::open(&src).await.map_err(err)?;
    let mut writer = tokio::fs::File::create(&destination).await.map_err(err)?;
    tokio::io::copy(&mut reader, &mut writer)
        .await
        .map_err(err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Compilation
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_available_engines() -> CmdResult<Vec<EngineInfo>> {
    tokio::task::spawn_blocking(|| {
        TeXEngine::ALL
            .iter()
            .map(|&engine| {
                let path = engine.locate();
                EngineInfo {
                    engine,
                    installed: path.is_some(),
                    path: path.map(|p| p.to_string_lossy().into_owned()),
                }
            })
            .collect()
    })
    .await
    .map_err(err)
}

struct CompilingGuard {
    flag: Arc<AtomicBool>,
    finished_ms: Arc<AtomicU64>,
}

impl Drop for CompilingGuard {
    fn drop(&mut self) {
        self.finished_ms.store(epoch_ms(), Ordering::SeqCst);
        self.flag.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
async fn compile_tex(
    state: State<'_, AppState>,
    entry_point: String,
    engine: TeXEngine,
    options: Option<CompileOptions>,
) -> CmdResult<Value> {
    let project = state.project()?;
    let entry = project.resolve(&entry_point).map_err(anyhow_err)?;
    let output_dir = project.resolve(DEFAULT_OUTPUT_DIR).map_err(anyhow_err)?;
    let mut opts = options.unwrap_or_default();
    opts.synctex = true;

    let _guard = state.compile_lock.lock().await;
    state.compiling.store(true, Ordering::SeqCst);
    let _compiling_guard = CompilingGuard {
        flag: state.compiling.clone(),
        finished_ms: state.last_compile_finished_ms.clone(),
    };

    let result = compiler::compile_with(engine, &entry, &output_dir, &opts)
        .await
        .map_err(anyhow_err)?;
    Ok(project.relativize_compilation(&entry, &result))
}

#[tauri::command]
async fn clear_build_dir(state: State<'_, AppState>) -> CmdResult<()> {
    let dir = state
        .project()?
        .resolve(DEFAULT_OUTPUT_DIR)
        .map_err(anyhow_err)?;
    if dir.exists() {
        tokio::fs::remove_dir_all(&dir).await.map_err(err)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SyncTeX
// ---------------------------------------------------------------------------

fn output_pdf(project: &Project, main_document: &str) -> CmdResult<PathBuf> {
    let stem = Path::new(main_document)
        .file_stem()
        .ok_or("invalid main document")?
        .to_string_lossy()
        .into_owned();
    let pdf = project
        .resolve(&format!("{DEFAULT_OUTPUT_DIR}/{stem}.pdf"))
        .map_err(anyhow_err)?;
    if !pdf.is_file() {
        return Err("compile the project first".into());
    }
    Ok(pdf)
}

#[tauri::command]
async fn synctex_forward(
    state: State<'_, AppState>,
    main_document: String,
    file: String,
    line: u32,
    column: u32,
) -> CmdResult<Vec<synctex::PdfLocation>> {
    let project = state.project()?;
    let pdf = output_pdf(&project, &main_document)?;
    let source = project.resolve(&file).map_err(anyhow_err)?;
    synctex::forward(&pdf, &source, line, column)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
async fn synctex_inverse(
    state: State<'_, AppState>,
    main_document: String,
    page: u32,
    x: f64,
    y: f64,
) -> CmdResult<Option<SyncTexSource>> {
    let project = state.project()?;
    let pdf = output_pdf(&project, &main_document)?;
    let Some(loc) = synctex::inverse(&pdf, page, x, y)
        .await
        .map_err(anyhow_err)?
    else {
        return Ok(None);
    };
    // SyncTeX reports paths like `/root/./chapters/intro.tex`; only files inside the project are openable.
    let file = loc
        .file
        .canonicalize()
        .ok()
        .filter(|p| p.starts_with(project.root()))
        .map(|p| project.relative(&p));
    Ok(file.map(|file| SyncTexSource {
        file,
        line: loc.line,
    }))
}

#[tauri::command]
async fn synctex_available() -> CmdResult<bool> {
    tokio::task::spawn_blocking(synctex::is_available)
        .await
        .map_err(err)
}

/// Opens a folder or URL with the system's default handler (Finder, Explorer, xdg-open).
async fn open_with_system(target: String) -> CmdResult<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut child = tokio::process::Command::new(opener)
        .arg(&target)
        .spawn()
        .map_err(err)?;
    // Reap the helper process in the background so it never lingers as a zombie.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}

/// Opens the system file manager on a folder (Finder on macOS).
#[tauri::command]
async fn reveal_in_file_manager(path: String) -> CmdResult<()> {
    open_with_system(path).await
}

/// Opens a web page in the default browser (Help menu links).
#[tauri::command]
async fn open_external(url: String) -> CmdResult<()> {
    if !url.starts_with("https://") {
        return Err("only https links can be opened".into());
    }
    open_with_system(url).await
}

/// Project folder passed on the command line (`Underleaf path/to/project`), if any.
#[tauri::command]
async fn initial_project() -> CmdResult<Option<String>> {
    tokio::task::spawn_blocking(|| {
        std::env::args()
            .skip(1)
            .find(|a| !a.starts_with('-') && Path::new(a).is_dir())
            .and_then(|a| std::fs::canonicalize(a).ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(err)
}

/// Called by the UI after it has flushed pending saves in response to `app://exit-requested`.
#[tauri::command]
fn confirm_exit(app: AppHandle, state: State<'_, AppState>) {
    tracing::info!("pending edits saved, exiting");
    state.exit_allowed.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// The quit request is waiting for the user (e.g. an unresolved disk conflict): keep running.
#[tauri::command]
fn hold_exit(state: State<'_, AppState>) {
    state.exit_request.fetch_add(1, Ordering::SeqCst);
}

/// Surfaces webview errors in the terminal, where `tauri dev` users look first.
#[tauri::command]
fn frontend_log(level: String, message: String) {
    match level.as_str() {
        "error" => tracing::error!(target: "frontend", "{message}"),
        "warn" => tracing::warn!(target: "frontend", "{message}"),
        _ => tracing::info!(target: "frontend", "{message}"),
    }
}

// ---------------------------------------------------------------------------
// File watching
// ---------------------------------------------------------------------------

/// Watches the project and emits debounced change events:
/// - `project://changed` `{ paths }` for source edits (by the user elsewhere or by an MCP agent)
/// - `project://pdf-changed` when a PDF is rebuilt outside this app (e.g. an agent ran `compile_tex`)
fn start_watcher(
    app: AppHandle,
    root: PathBuf,
    compiling: Arc<AtomicBool>,
    last_compile_finished_ms: Arc<AtomicU64>,
) -> notify::Result<RecommendedWatcher> {
    let (tx, rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(tx)?;
    watcher.watch(&root, RecursiveMode::Recursive)?;

    std::thread::spawn(move || {
        // Ends when the watcher (and therefore the sender) is dropped.
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            let deadline = Instant::now() + Duration::from_millis(250);
            while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                batch.push(ev);
            }

            let mut changed = BTreeSet::new();
            let mut pdf_changed = false;
            for ev in batch.into_iter().flatten() {
                if ev.kind.is_access()
                    || matches!(ev.kind, EventKind::Modify(ModifyKind::Metadata(_)))
                {
                    continue;
                }
                for path in ev.paths {
                    let Ok(rel) = path.strip_prefix(&root) else {
                        continue;
                    };
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    if rel.starts_with(DEFAULT_OUTPUT_DIR) {
                        pdf_changed |= rel.ends_with(".pdf");
                        continue;
                    }
                    let name = rel.rsplit('/').next().unwrap_or("");
                    // Compare whole folder names: `.gitignore` and `.github/` are project files.
                    let top = rel.split('/').next().unwrap_or("");
                    if rel.is_empty()
                        || matches!(
                            top,
                            ".git"
                                | ".texcraft"
                                | ".olcli-base"
                                | ".olcli.json"
                                | ".olignore"
                                | "node_modules"
                                | "target"
                        )
                        || name == ".DS_Store"
                        || name == compiler::BUILD_LOCK_FILE
                        || name.ends_with(".texcraft-tmp")
                    {
                        continue;
                    }
                    changed.insert(rel);
                }
            }
            if !changed.is_empty() {
                let _ = app.emit("project://changed", json!({ "paths": changed }));
            }
            let own_compile_echo = compiling.load(Ordering::SeqCst)
                || epoch_ms().saturating_sub(last_compile_finished_ms.load(Ordering::SeqCst))
                    < 1500;
            if pdf_changed && !own_compile_echo {
                let _ = app.emit("project://pdf-changed", ());
            }
        }
    });
    Ok(watcher)
}

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    texcraft_core::env::fix_path();

    // `Underleaf --mcp [--root DIR]` runs the headless MCP server instead of the GUI.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--mcp") {
        let root = args
            .iter()
            .position(|a| a == "--root")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
        if let Err(e) = runtime.block_on(texcraft_core::mcp_server::run(root)) {
            eprintln!("texcraft MCP server error: {e:#}");
            std::process::exit(1);
        }
        return;
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(menu::MenuState::default())
        .setup(|app| {
            // Paint only the native window. The webview must stay transparent over glass.
            #[cfg(target_os = "macos")]
            if let Some(main) = app.get_webview_window("main") {
                main.as_ref()
                    .window()
                    .set_background_color(Some(tauri::window::Color(255, 255, 255, 255)))?;
            }
            menu::install(app.handle())?;
            overleaf_bridge::pause::watch(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            glass::layer_glass,
            backups::local_backups,
            backups::export_backup,
            backups::history::preview_version,
            backups::history::restore_version,
            backups::cached_review,
            overleaf_bridge::sync::sync_draft,
            overleaf_bridge::sync::compare_overleaf,
            overleaf_bridge::sync::sync_overleaf,
            overleaf_bridge::sync::copy_remote_file,
            overleaf_bridge::overleaf_status,
            overleaf_bridge::overleaf_sign_in,
            overleaf_bridge::overleaf_projects,
            overleaf_bridge::checkout::overleaf_checkout,
            overleaf_bridge::overleaf_review,
            overleaf_bridge::actions::overleaf_review_action,
            overleaf_bridge::pause::incognito_status,
            overleaf_bridge::pause::set_incognito,
            overleaf_bridge::pause::release_now,
            overleaf_bridge::pause::end_incognito,
            open_project,
            create_project,
            close_project,
            rename_open_project,
            save_project_settings,
            get_tree,
            read_project_file,
            read_binary_file,
            write_project_file,
            create_file,
            create_folder,
            rename_path,
            delete_path,
            import_files,
            export_file,
            list_available_engines,
            compile_tex,
            clear_build_dir,
            synctex_forward,
            synctex_inverse,
            synctex_available,
            initial_project,
            confirm_exit,
            hold_exit,
            reveal_in_file_manager,
            open_external,
            menu::update_menu_state,
            visibility::visibility_outline,
            visibility::set_visibility,
            visibility::export_passages,
            export::export_aux,
            export::check_export,
            export::write_export,
            ai::providers::ai_providers,
            ai::providers::ai_provider_page,
            ai::providers::ai_sign_in,
            ai::providers::ai_sign_in_cancel,
            ai::providers::ai_sign_out,
            ai::ai_send,
            ai::ai_cancel,
            ai::grammar_prepare,
            ai::grammar_send,
            ai::grammar_cancel,
            ai::verify_prepare,
            ai::verify_apply,
            ai::results::result_links,
            ai::results::result_files,
            ai::results::result_columns,
            ai::results::read_result_link,
            ai::results::save_result_link,
            ai::results::remove_result_link,
            ai::results::result_figure_current,
            ai::chat::chat_folders,
            ai::chat::chat_add_folder,
            ai::chat::chat_remove_folder,
            ai::chat::chat_files,
            ai::chat::chat_excerpt,
            ai::chat::chat_sources,
            ai::chat::chat_prepare,
            ai::chat::chat_send,
            ai::chat::chat_stop,
            ai::chat::chat_reset,
            projects::rename_project_folder,
            projects::move_project_folder,
            projects::trash_project_folder,
            frontend_log,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Underleaf")
        .run(|app, event| {
            // Claude Code processes must not outlive the app.
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                ai::shutdown();
            }
            // Quitting (⌘Q, Dock → Quit) would drop edits still waiting for autosave: let the
            // UI save first. It answers with `confirm_exit`; a timeout guards against a hung UI.
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                let state = app.state::<AppState>();
                if state.exit_allowed.load(Ordering::SeqCst) || app.webview_windows().is_empty() {
                    return;
                }
                api.prevent_exit();
                let request = state.exit_request.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = app.emit("app://exit-requested", ());
                let handle = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(3));
                    let state = handle.state::<AppState>();
                    if state.exit_request.load(Ordering::SeqCst) != request {
                        return;
                    }
                    state.exit_allowed.store(true, Ordering::SeqCst);
                    handle.exit(0);
                });
            }
        });
}
