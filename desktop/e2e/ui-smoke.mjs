// UI smoke test: renders the frontend in WebKit (the engine Tauri uses on macOS) with the
// Tauri IPC bridged to Node, serving a real project folder, and saves screenshots.
//
// Usage: node e2e/ui-smoke.mjs [project_dir] [out_dir] [url]
// Defaults to the bundled fixture (e2e/fixture) and writes screenshots to e2e/screenshots.
// Requires the Vite dev server (`npm run dev`) and a compiled PDF in
// <project_dir>/.texcraft/build/main.pdf or <project_dir>/build/main.pdf.
import { chromium, webkit } from "playwright";
import fs from "node:fs";
import path from "node:path";

const here = path.dirname(new URL(import.meta.url).pathname);
const [projectDir = path.join(here, "fixture"), outDir = path.join(here, "screenshots"), url = "http://localhost:1420"] =
  process.argv.slice(2);
const root = fs.realpathSync(projectDir);
// Path shown in the UI (e.g. DISPLAY_ROOT=/Users/you/Documents/thesis for README screenshots).
const displayRoot = process.env.DISPLAY_ROOT ?? root;
fs.mkdirSync(outDir, { recursive: true });

function tree(dir = root) {
  return fs
    .readdirSync(dir, { withFileTypes: true })
    .filter((e) => !e.name.startsWith("."))
    .map((e) => {
      const full = path.join(dir, e.name);
      const rel = path.relative(root, full);
      return e.isDirectory()
        ? { name: e.name, path: rel, isDir: true, children: tree(full) }
        : { name: e.name, path: rel, isDir: false };
    })
    .sort((a, b) => Number(b.isDir) - Number(a.isDir) || a.name.localeCompare(b.name));
}

let failCompile = false;
let exitConfirmed = false;
let exitHeld = false;
// Which project the backend has open, and the project each write went to.
let openRoot = null;
let openDelay = 0;
let deleteDelay = 0;
let writesAtDelete;
const writes = [];
const settingsWrites = [];
let inverseCalls = 0;
let savedSettings = null;
let renamedTo = null;
// Answer of the native "Replace files?" dialog, and calls to import_files.
let askAnswer = false;
const imports = [];
// Markdown export: the saved selection and the files written.
const exportSelection = new Set();
const exportWrites = [];
const sampleSection = "\\section{Introduction}\nSample text to export.\n";
// Files "deleted on disk" during the test.
const deleted = new Set();
const pdfRel = fs.existsSync(path.join(root, ".texcraft/build/main.pdf")) ? ".texcraft/build/main.pdf" : "build/main.pdf";
// Files saved by the app during the test (the real project folder is never modified).
const written = new Map();
let lastMenuSync = null;
const errors = [];

let restored = false;
let syncDraft;
let reviewDraft;
let paused = null;
let syncCount = 0;
let comparisons = 0;
const signedOut = [];
const handlers = {
  initial_project: () => (process.env.NO_PROJECT ? null : root),
  open_project: ({ path: p } = {}) => {
    openRoot = p ?? displayRoot;
    return new Promise((resolve) => setTimeout(() => resolve(handlers.project_info(openRoot)), openDelay));
  },
  delete_path: ({ path: p }) => {
    writesAtDelete = writes.length;
    deleted.add(p);
    written.delete(p);
    return new Promise((resolve) => setTimeout(() => resolve(null), deleteDelay));
  },
  hold_exit: () => {
    exitHeld = true;
    return null;
  },
  project_info: (projectRoot = displayRoot) => ({
    root: projectRoot,
    name: path.basename(projectRoot),
    overleafName: process.env.DOCS ? null : "Sample",
    mainDocument: "main.tex",
    tree: tree(),
    mcpCommand: ["/Applications/Underleaf.app/Contents/MacOS/underleaf", "--mcp", "--root", displayRoot],
  }),
  incognito_status: () => paused,
  set_incognito: ({ releaseAt }) => {
    paused = { since: Date.now(), releaseAt, state: releaseAt ? "scheduled" : "private", reason: null, elsewhere: false };
    return null;
  },
  release_now: () => {
    paused = { ...paused, releaseAt: Date.now(), state: "overdue" };
    return null;
  },
  end_incognito: () => {
    paused = null;
    return null;
  },
  sync_draft: ({ kind, draft }) => {
    if (kind === "review") {
      if (draft === null) return reviewDraft ?? null;
      reviewDraft = draft;
      return null;
    }
    if (draft === null) return syncDraft ?? null;
    syncDraft = draft;
    return null;
  },
  compare_overleaf: () => {
    comparisons++;
    return { projectId: "sample", files: [
      { path: "main.tex", version: 7, blocked: null, hasRemote: true,
        base: "The study covered two regions.\n", local: "The study covered three regions.\n",
        remote: "The study covered two coastal regions.\n" },
      { path: "refs.bib", version: 5, blocked: null, hasRemote: true,
        base: "% First edition", local: "% Second edition", remote: "% First edition" },
      { path: "figures/leaf.png", blocked: "Compare separate copies.", hasRemote: true },
    ] };
  },
  sync_overleaf: ({ resolutions }) => {
    if (resolutions.length !== 2 || resolutions[0].text !== "The study covered three coastal regions.\n") {
      throw new Error("incorrect resolution");
    }
    syncCount++;
    return null;
  },
  local_backups: () => [
    { created: 1783501200000, reviewed: 1783500700000, files: ["chapters/method.tex", "figures/leaf.png", "main.tex", "refs.bib"] },
    { created: 1783491000000, reviewed: null, files: ["main.tex"], pulled: true },
  ],
  preview_version: ({ id }) => ({
    digest: "working-copy",
    files: [
      { path: "main.tex", action: "Replace", current: "Introduction\nWe measured the effect in all regions.\n", saved: "Introduction\nWe measured the effect in three regions.\n" },
      { path: "figures/leaf.png", action: "Unchanged", saved: null, current: null },
      { path: "notes.tex", action: "Remove", current: "Notes", saved: "" },
    ],
    review: id === 1783501200000 ? {
      refreshed: 1783500700000, changes: [],
      comments: [{ threadId: "thread", selectedText: "three regions", path: "main.tex", line: 13,
        messages: [{ id: "comment", user: { name: "Sam" }, content: "Which regions did you include?" }] }],
    } : null,
  }),
  restore_version: ({ id, digest }) => {
    if (id !== 1783491000000 || digest !== "working-copy") throw new Error("wrong restore request");
    restored = true;
    written.set("main.tex", "% Restored sample\n" + fs.readFileSync(path.join(root, "main.tex"), "utf8"));
  },
  get_tree: () => tree().filter((n) => !deleted.has(n.path)),
  import_files: ({ targetDir, sources, overwrite }) => {
    imports.push({ targetDir, names: sources.map((s) => path.basename(s.path)), overwrite });
    return sources.map((s) => (targetDir ? `${targetDir}/` : "") + path.basename(s.path));
  },
  close_project: () => null,
  list_available_engines: () => [
    { engine: "tectonic", installed: true, path: "/opt/homebrew/bin/tectonic" },
    { engine: "pdflatex", installed: true, path: "/Library/TeX/texbin/pdflatex" },
    { engine: "xelatex", installed: true, path: "/Library/TeX/texbin/xelatex" },
    { engine: "lualatex", installed: false, path: null },
  ],
  synctex_available: () => true,
  visibility_outline: () => ({
    revision: "sample",
    warnings: [],
    sections: [
      { id: "intro", level: 2, title: "Introduction", path: "main.tex", line: 10, front: false, blocked: false,
        state: exportSelection.has("intro") ? "visible" : "hidden" },
      { id: "results", level: 2, title: "Results", path: "main.tex", line: 21, front: false, blocked: false, state: "changed" },
    ],
  }),
  set_visibility: ({ ids }) => {
    exportSelection.clear();
    ids.forEach((id) => exportSelection.add(id));
  },
  export_passages: () => ({
    withheld: 0,
    passages: exportSelection.has("intro")
      ? [{ section: "intro", path: "main.tex", from: 0, to: sampleSection.length, line: 10, text: sampleSection }]
      : [],
  }),
  export_aux: () => ({ aux: [], problems: [] }),
  check_export: () => null,
  write_export: (_, { headers }) => {
    exportWrites.push(decodeURIComponent(headers.name));
  },
  read_project_file: ({ path: p }) => {
    if (deleted.has(p)) throw new Error(`cannot access ${p}`);
    return written.get(p) ?? fs.readFileSync(path.join(root, p), "utf8");
  },
  read_binary_file: ({ path: p }) => ({ __bytes: [...fs.readFileSync(path.join(root, p))] }),
  write_project_file: ({ path: p, content }) => {
    deleted.delete(p);
    written.set(p, content);
    writes.push({ root: openRoot, path: p, content });
    return null;
  },
  compile_tex: ({ engine }) => ({
    engine,
    success: !failCompile,
    exit_code: failCompile ? 1 : 0,
    pdf_path: failCompile ? null : pdfRel,
    log_path: ".texcraft/build/main.log",
    synctex_path: ".texcraft/build/main.synctex.gz",
    duration_ms: 812,
    stdout: "",
    stderr: "",
    errors: failCompile
      ? [{ kind: "error", message: "Undefined control sequence.", file: "chapters/method.tex", line: 2 }]
      : [],
    warnings: [
      { kind: "warning", message: "Citation `lamport' on page 1 undefined on input line 12.", file: "main.tex", line: 12 },
      { kind: "bad_box", message: "Overfull \\hbox (4.2pt too wide) in paragraph at lines 13--14", file: "main.tex", line: 13 },
    ],
  }),
  synctex_forward: () => [{ page: 1, h: 133.8, v: 300, width: 343.7, height: 10 }],
  synctex_inverse: () => {
    inverseCalls++;
    return { file: "main.tex", line: 12 };
  },
  update_menu_state: ({ sync }) => {
    lastMenuSync = sync;
    return null;
  },
  open_external: () => null,
  save_project_settings: ({ settings }) => {
    savedSettings = settings;
    settingsWrites.push({ root: openRoot, engine: settings.engine });
    return null;
  },
  rename_open_project: ({ newName }) => {
    renamedTo = newName;
    return { ...handlers.project_info(), root: path.join(path.dirname(displayRoot), newName), name: newName };
  },
  confirm_exit: () => {
    exitConfirmed = true;
    return null;
  },
  reveal_in_file_manager: () => null,
  // No AI tool is ever run here: signed-in plans, a fixed preview and one correction.
  ai_providers: () => [
    ["claude", "max", true, "sonnet", "Sonnet"],
    ["codex", "pro", true, "gpt-sample", "GPT Sample"],
    ["antigravity", "pro", false, "flash-sample", "Sample Flash"],
  ].map(([provider, plan, chat, id, name]) => ({
    provider, installed: true, version: "1.0.0", signedIn: !signedOut.includes(provider), plan, chat,
    limits: [{ label: "Weekly", used: 34, resetsAt: null }],
    models: [{ id, name, efforts: ["low", "medium"], problem: null }],
    problem: signedOut.includes(provider) ? "Sign in first." : null,
  })),
  ai_sign_out: ({ provider }) => {
    signedOut.push(provider);
    return null;
  },
  grammar_prepare: ({ choice }) => ({
    id: "sample", choice, instructions: "Sample instructions.", input: '[{"id":0,"text":"Sample text."}]',
    estimatedTokens: 12, withheld: 0,
  }),
  result_links: () => [{
    id: "1", name: "Line count", figure: "fig:leaf", image: "figures/leaf.png", folder: null, path: "results.csv",
    select: { kind: "table", filters: [], column: "lines", statistic: "value" }, units: "", scale: 1, run: "sample run",
    selection: "column lines", value: 2, calculation: "1 row", error: null, stale: true,
  }],
  result_files: () => ["results.csv"],
  result_columns: () => ({ kind: "table", columns: ["lines"], rows: 1 }),
  read_result_link: () => ({ value: 2, calculation: "1 row", coordinates: [] }),
  save_result_link: () => ({ value: 2 }),
  remove_result_link: () => null,
  result_figure_current: () => null,
  verify_prepare: ({ choice }) => ({
    id: "numbers", choice, instructions: "Sample instructions.", input: "Manuscript:\nSample text.",
    estimatedTokens: 12, withheld: 1,
  }),
  verify_apply: () => {
    const text = written.get("main.tex") ?? fs.readFileSync(path.join(root, "main.tex"), "utf8");
    const from = text.indexOf("a line of text");
    return [{ path: "main.tex", from, to: from + 1, expected: "a", insert: "one" }];
  },
  ai_send: ({ id }) => {
    if (id === "numbers") {
      return {
        suggestions: [], discarded: 0, inputTokens: 30, outputTokens: 8, model: "claude-sample",
        report: {
          claims: [{
            id: 0, section: "Introduction", path: "main.tex", line: 12, before: "this is ", number: "a",
            after: " line of text", status: "outdated", reason: null, replacement: "one", current: "one",
            why: "Sample.", link: { name: "Line count", file: "results.csv", selection: "column lines",
              calculation: "1 row", figure: "fig:leaf", stale: true },
          }],
          findings: [], discarded: 0, outline: ["Introduction", "Results"], checked: 1, total: 2,
        },
      };
    }
    if (id !== "sample") throw new Error("sent something that was not previewed");
    const text = written.get("main.tex") ?? fs.readFileSync(path.join(root, "main.tex"), "utf8");
    const original = "Introduction";
    const from = text.indexOf("\\section{" + original) + "\\section{".length;
    const to = from + original.length;
    return {
      discarded: 0, inputTokens: 20, outputTokens: 5, model: "claude-sample",
      suggestions: [{ id: 0, path: "main.tex", from, to, original, replacement: "Overview", reason: "Sample reason.",
        before: text.slice(Math.max(0, from - 24), from), after: text.slice(to, to + 24) }],
    };
  },
  ai_cancel: () => null,
  chat_folders: () => [],
  chat_prepare: ({ question, choice }) => ({
    id: "question", choice, instructions: "Sample instructions.", input: `Question:\n${question}`,
    sections: [{ id: "s1", title: "Introduction" }], folders: [], estimatedTokens: 12, withheld: 0, plain: false,
  }),
  chat_reset: () => null,
  frontend_log: ({ level, message }) => {
    if (level === "error") errors.push(message);
    console.log(`[frontend:${level}] ${message}`);
  },
};

const benchmark = process.env.BENCH;
if (benchmark === "large") {
  const main = fs.readFileSync(path.join(root, "main.tex"), "utf8");
  written.set("main.tex", main.replace("\\end{document}",
    "A synthetic paragraph with an equation $x^2 + y^2$ and a reference to \\ref{sec:intro}.\n\n".repeat(5000) + "\\end{document}"));
}
const engine = process.env.BENCH_BROWSER === "chromium" ? chromium : webkit;
const server = benchmark ? await engine.launchServer() : null;
const browser = server ? await engine.connect(server.wsEndpoint()) : await webkit.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
page.on("pageerror", (e) => {
  errors.push(String(e));
  console.log("[pageerror]", e);
});
page.on("console", (m) => m.type() === "error" && console.log("[console.error]", m.text()));

await page.exposeFunction("__bridge", (cmd, args, options) => {
  // plugin-dialog's ask() shows a message dialog and compares the pressed button's label.
  if (cmd === "plugin:dialog|message") {
    const [ok, cancel] = args?.buttons?.OkCancelCustom ?? ["Yes", "No"];
    return askAnswer ? ok : cancel;
  }
  if (cmd === "plugin:dialog|open") return path.join(path.dirname(displayRoot), "other-project");
  if (cmd.startsWith("plugin:")) return null;
  const h = handlers[cmd];
  if (!h) throw new Error(`unmocked command ${cmd}`);
  return h(args ?? {}, options);
});
await page.addInitScript(() => {
  let next = 1;
  const callbacks = new Map();
  const listeners = [];
  // Lets the test fire native events such as `menu://action`.
  window.__emit = (event, payload) =>
    listeners.filter((l) => l.event === event).forEach((l) => callbacks.get(l.handler)?.({ event, id: 0, payload }));
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback: (cb) => {
      const id = next++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: () => undefined,
    convertFileSrc: (p) => p,
    invoke: async (cmd, args, options) => {
      if (cmd === "plugin:event|listen") {
        listeners.push({ event: args.event, handler: args.handler });
        return next++;
      }
      if (cmd === "layer_glass") {
        window.__glassFrames = args.frames;
        window.__glassDark = args.dark;
        window.__clearFrame = args.clear;
        return window.__nativeGlass && args.frames.length > 0;
      }
      if (cmd === "cached_review") return window.__cached ?? null;
      // The answer arrives on the channel, which cannot cross into the test process.
      if (cmd === "chat_send") {
        if (args.id !== "question" || !args.choice) throw new Error("sent something that was not previewed");
        const send = (event) => args.onEvent.onmessage(event);
        send({ type: "text", text: "Reading. ", model: null });
        send({ type: "read", label: "Read section Introduction", refused: false, target: null });
        send({ type: "text", text: "\n\nSee [section: Missing].", model: null });
        send({ type: "done", model: "claude-sample", inputTokens: 20, outputTokens: 5, segments: [
          { text: "Reading. \n\nSee ", cite: null },
          { text: "[section: Missing]", cite: { verified: false, target: null } },
          { text: ".", cite: null },
        ] });
        return;
      }
      if (cmd === "overleaf_review") {
        if (window.__offline) throw { kind: "timeout" };
        const thread = { threadId: "thread", path: "main.tex", line: 13, column: 7, selectedText: "world", resolved: false, messages: [] };
        thread.messages.push({ id: "note", content: "Could we define this term?", user: { name: "Sam" } });
        const comments = [thread];
        if (window.__twoThreads) comments.push({
          ...thread, threadId: "second", selectedText: "Hello", column: 1,
          messages: [{ id: "note2", content: "Check the greeting.", user: { name: "Jo" } }],
        });
        window.__cached = { projectId: "sample", comments, changes: [], refreshed: 1783500700000 };
        return window.__cached;
      }
      if (cmd === "overleaf_review_action") {
        window.__actions.push(args.action);
        if (window.__expired) throw { kind: "signInRequired" };
        return;
      }
      if (cmd === "overleaf_sign_in") {
        window.__expired = false;
        return;
      }
      if (cmd === "open_project") window.openStarted = performance.now();
      const r = await window.__bridge(cmd, args, options);
      return r && r.__bytes ? new Uint8Array(r.__bytes).buffer : r;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };
});

const menu = (id) => page.evaluate((id) => window.__emit("menu://action", id), id);

const shot = async (name) => {
  await page.waitForTimeout(700);
  await page.screenshot({ path: path.join(outDir, `${name}.png`) });
  console.log("screenshot", name);
};

if (server) {
  try {
    const { measure } = await import("./performance.mjs");
    await measure(page, url, server.process().pid);
    if (errors.length) throw new Error(errors.join("\n"));
  } finally {
    await browser.close();
    await server.close();
  }
  process.exit(0);
}

await page.goto(url);
await page.waitForSelector(".pdf-page canvas", { timeout: 20000 });
await shot("1-editor-dark");

// --- Editor behaviour regressions (skipped with DOCS=1 for clean README screenshots) ---
if (!process.env.DOCS) {
const source = page.locator(".cm-content").first();
const original = await source.elementHandle();
await source.click();
await page.keyboard.press("Meta+ArrowUp");
await page.keyboard.type("% Sample");
await page.keyboard.press("Enter");
await page.getByTitle("Layers", { exact: true }).click();
if (await page.getByRole("dialog").count()) throw new Error("opening Layers interrupted writing");
const tool = name => page.locator(".point[title='" + name + "']");
await menu("theme:dark");
await page.waitForFunction(() => getComputedStyle(document.querySelector(".cm-editor")).backgroundColor === "rgb(23, 39, 33)");
await tool("Files").click();
const gutter = page.locator(".layered .cm-gutters-before");
if (await gutter.evaluate(el => getComputedStyle(el).borderRightWidth) !== "0px") {
  throw new Error("unexpected divider beside line numbers");
}
await shot("forest-files");
await tool("Files").click();
await page.locator("[data-layer=files]").waitFor({state:"detached"});
async function checkWritingTools() {
  await source.focus();
  await page.keyboard.press("Meta+ArrowUp");
  const firstLine = page.locator(".cm-line").first();
  const before = await firstLine.innerText();
  async function checkInsertion(tex) {
    await page.waitForSelector(".cm-content:focus");
    if (await firstLine.innerText() !== tex + before) throw new Error("Unexpected insertion: " + await firstLine.innerText());
    await page.keyboard.press("Meta+z");
    if (await firstLine.innerText() !== before) throw new Error("Undo did not restore the line");
  }

  await menu("insert.symbols");
  await page.getByLabel("Search symbols").fill("approximately");
  await page.getByRole("button", { name: "Favourite \\approx" }).click();
  await page.getByLabel("Search symbols").focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await checkInsertion("$\\approx$");

  await menu("insert.equations");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Fraction" }).click();
  await dialog.locator("math").waitFor();
  await dialog.getByLabel("Equation style").selectOption("inline");
  await dialog.getByRole("button", { name: "Insert equation" }).click();
  await checkInsertion("$\\frac{a}{b}$");

  await menu("insert.citations");
  await dialog.getByLabel("Search citations").fill("Knuth 1984");
  await dialog.getByRole("checkbox").check();
  await dialog.getByLabel("Search citations").fill("Taylor 2024");
  await dialog.getByRole("checkbox").check();
  await dialog.getByRole("button", { name: "Insert citation" }).click();
  await checkInsertion("\\cite{knuth,example}");

  await menu("insert.references");
  await dialog.getByLabel("Search references").fill("eq:gauss");
  await dialog.getByRole("radio").check();
  await dialog.getByRole("button", { name: "Insert reference" }).click();
  await checkInsertion("\\eqref{eq:gauss}");

  await menu("insert.figures");
  await dialog.getByTitle("figures/leaf.png").click();
  await dialog.getByLabel("Caption").fill("Another leaf.");
  await dialog.getByRole("button", { name: "Insert figure" }).click();
  await page.locator(".cm-line", { hasText: "fig:leaf-2" }).waitFor();
  await page.keyboard.press("Meta+z");
  if (await firstLine.innerText() !== before) throw new Error("Undo did not remove the figure");

  await menu("insert.tables");
  await dialog.getByLabel("Row 1, column 1").fill("Leaf");
  await dialog.getByRole("button", { name: "Insert table" }).click();
  const row = page.locator(".cm-line", { hasText: "Leaf &" });
  await row.click();
  await menu("insert.tables");
  await dialog.getByLabel("Row 1, column 2").fill("Count");
  await dialog.getByRole("button", { name: "Update table" }).click();
  await page.locator(".cm-line", { hasText: "Leaf & Count" }).waitFor();
  await page.keyboard.press("Meta+z");
  await row.waitFor();
  if (await page.locator(".cm-line", { hasText: "Leaf & Count" }).count()) throw new Error("Undo did not restore the table");
  await page.keyboard.press("Meta+z");
  if (await firstLine.innerText() !== before) throw new Error("Undo did not remove the table");
}
await checkWritingTools();

// Export: tick a section, check the preview, write into a chosen folder.
async function checkExport() {
  await menu("file.export_markdown");
  const dialog = page.getByRole("dialog", { name: "Export to Markdown" });
  await dialog.getByText("Outline changed. Select again.").waitFor();
  await dialog.getByRole("checkbox", { name: "Introduction" }).click();
  await dialog.getByRole("button", { name: "Preview" }).click();
  await dialog.getByLabel("Markdown preview").getByText("# Introduction").waitFor();
  await dialog.getByRole("button", { name: "Choose folder…" }).click();
  await dialog.waitFor({ state: "detached" });
  if (exportWrites.join() !== "manuscript.md") throw new Error("unexpected export files: " + exportWrites);
  console.log("ok  markdown export");
}
await checkExport();
const initial = await source.boundingBox();
const plus = page.getByTitle("Add shortcut");
await plus.click();
await page.getByRole("menuitem", { name: "Word count" }).click();
await tool("Word count").click();
await page.locator("[data-layer=words]").getByText("Total Words:").waitFor();
if (await page.getByRole("dialog").count()) throw new Error("word count opened a modal");
await tool("Word count").click();
await page.locator("[data-layer=words]").waitFor({state: "detached"});
await tool("Word count").hover();
await page.mouse.down();
const bin = page.getByTitle("Remove shortcut");
await bin.waitFor({ timeout: 2000 });
const target = await bin.boundingBox();
await page.mouse.move(target.x + 20, target.y + 20, { steps: 8 });
await page.mouse.up();
await tool("Word count").waitFor({ state: "detached", timeout: 2000 });
if (await bin.count() || !(await plus.isVisible())) throw new Error("shortcut removal left stale controls");
await menu("app.settings");
await page.locator(".tool-layer[aria-modal=false]").waitFor({timeout: 2000});
await page.getByRole("button", { name: "Appearance" }).click();
const glass = page.getByRole("switch", { name: "Liquid Glass" });
await glass.click();
await page.waitForSelector(".desk:not(.glass)");
if (JSON.parse(await page.evaluate(() => localStorage.getItem("underleaf:settings"))).liquidGlass !== false) {
  throw new Error("glass preference was not saved");
}
// Simulate the native acknowledgement only. AppKit rendering needs a Mac.
await page.evaluate(() => { window.__nativeGlass = true; });
await glass.click();
await page.waitForSelector(".native-glass");
await page.keyboard.press("Escape");
await page.emulateMedia({ reducedMotion: "reduce" });
await tool("Files").click();
const fileLayer = page.locator("[data-layer=files]");
if (await fileLayer.locator(".contents").evaluate(el => getComputedStyle(el).opacity) !== "1") {
  throw new Error("Reduce Motion should reveal the complete panel immediately");
}
async function checkGlassAlignment() {
  await page.waitForFunction(() => {
    const controls = document.querySelectorAll(".desk .point, .desk .corner button, .desk .layer:not([inert])");
    return [...controls].every(el => {
      const rect = el.getBoundingClientRect();
      // The native origin is at the bottom, regardless of the window title bar.
      const frames = el.closest(".corner") ? [window.__clearFrame].filter(Boolean) : window.__glassFrames;
      return frames.some(([x, bottom, w, h]) =>
        Math.abs(x - rect.left) < 1 && Math.abs(innerHeight - bottom - rect.bottom) < 1 &&
        Math.abs(w - rect.width) < 1 && Math.abs(h - rect.height) < 1);
    });
  }, null, { timeout: 3000 });
}
await checkGlassAlignment();
await page.waitForFunction(() => window.__glassDark === true);
await page.emulateMedia({ colorScheme: "dark" });
await menu("theme:system");
await page.emulateMedia({ colorScheme: "light" });
await page.waitForFunction(() => window.__glassDark === false &&
  getComputedStyle(document.querySelector(".cm-editor")).backgroundColor === "rgb(255, 255, 255)");
const themeSwitch = page.locator(".theme-switch");
const themePosition = await themeSwitch.boundingBox();
const rim = () => fileLayer.locator(".glass-frame").evaluate(el => getComputedStyle(el).boxShadow);
const lightRim = await rim();
await page.getByRole("button", { name: "Switch to dark mode" }).click();
await page.waitForFunction(() => window.__glassDark === true);
if (await rim() === lightRim || !lightRim.includes("9px")) throw new Error("glass rims should differ by theme");
await page.getByRole("button", { name: "Switch to light mode" }).click();
await page.waitForFunction(() => window.__glassDark === false);
if (await rim() !== lightRim) throw new Error("light glow did not return");
await page.emulateMedia({ colorScheme: null });
if (!await fileLayer.evaluate(el => {
  const panel = el.getBoundingClientRect();
  const frame = window.__glassFrames.find(f => f[2] > 250);
  const transparent = node => getComputedStyle(node).backgroundColor === "rgba(0, 0, 0, 0)";
  return Math.abs(frame[0] - panel.x) < 1 && Math.abs(frame[2] - panel.width) < 1 &&
    transparent(document.body) && transparent(document.querySelector(".native-glass")) &&
    transparent(el.querySelector(".tree")) && !el.querySelector(".skin");
})) throw new Error("web surfaces obscure native glass or misalign with Files");
await tool("Files").click();
await fileLayer.waitFor({ state: "detached" });
await tool("Review").click();
const clearPoint = await page.locator(".corner button").boundingBox();
await tool("PDF").click();
const afterPdf = await page.locator(".corner button").boundingBox();
if (clearPoint.x !== afterPdf.x || clearPoint.y !== afterPdf.y) throw new Error("Clear desk moved on PDF open");
await page.locator("[data-layer=review] .contents").waitFor();
await page.locator("[data-layer=pdf] .contents").waitFor();
const pdfBackgrounds = await page.locator("[data-layer=pdf] .bg-pdf").evaluateAll(
  nodes => nodes.map(el => getComputedStyle(el).backgroundColor),
);
if (pdfBackgrounds.length !== 2 || pdfBackgrounds.some(color => color !== "rgba(0, 0, 0, 0)")) {
  throw new Error("PDF backdrop obscures the glass");
}
await checkGlassAlignment();
async function checkPdfCorners() {
  await page.waitForFunction(() => {
    const panel = document.querySelector("[data-layer=pdf]");
    const page = panel.querySelector(".pdf-page");
    const buttons = document.querySelector(".corner");
    if (!page || !buttons) return false;
    const outer = panel.getBoundingClientRect();
    const inner = panel.querySelector(".bg-pdf.overflow-auto").getBoundingClientRect();
    const dock = buttons.getBoundingClientRect();
    const radius = parseFloat(getComputedStyle(page).borderBottomLeftRadius);
    return Math.abs(inner.left - outer.left + radius - 24) < 1 &&
      Math.abs(inner.top - outer.top + radius - 24) < 1 &&
      Math.abs(outer.right - inner.right + radius - 24) < 1 &&
      Math.abs(outer.bottom - inner.bottom + radius - 24) < 1 &&
      Math.abs(page.getBoundingClientRect().left - inner.left) < 1 &&
      Math.abs(innerHeight - dock.bottom - 34) < 1 && Math.abs(innerWidth - dock.right - 32) < 1 &&
      Math.abs(page.getBoundingClientRect().width - inner.width) < 1;
  }, null, { timeout: 3000 });
}
await checkPdfCorners();
const proof = page.locator("[data-layer=pdf] .overflow-auto");
if (!await proof.evaluate(el => {
  const clear = document.querySelector(".corner button");
  return window.__clearFrame && !el.closest(".layer").style.maskImage &&
    getComputedStyle(clear).color === "rgba(0, 0, 0, 0)";
})) throw new Error("the foreground control should leave the PDF intact");
await proof.evaluate(el => { el.scrollTop = 96; });
if (await tool("PDF").evaluate(el => getComputedStyle(el).color) === await tool("Files").evaluate(el => getComputedStyle(el).color)) {
  throw new Error("open PDF shortcut looks inactive");
}
await page.locator("[data-layer=pdf] .pdf-pane").hover();
await page.getByTitle("Make room for PDF").click();
await checkGlassAlignment();
const afterPriority = await themeSwitch.boundingBox();
if (themePosition.x !== afterPriority.x || themePosition.y !== afterPriority.y) {
  throw new Error("theme switch moved on PDF priority");
}
await checkPdfCorners();
await page.locator("[data-layer=pdf] .overflow-auto").evaluate(el => {
  el.dispatchEvent(new WheelEvent("wheel", { deltaY: -800, ctrlKey: true, cancelable: true }));
});
await checkPdfCorners();
await page.locator("[data-layer=pdf] .pdf-pane").hover();
await page.getByTitle("Restore arrangement").click();
await checkPdfCorners();
if (!await proof.evaluate(el => Math.abs(el.scrollTop - 96) < 2 && el.scrollLeft === 0 && el.scrollWidth === el.clientWidth)) {
  throw new Error("PDF lost the reading position or gained horizontal scroll");
}
await page.setViewportSize({ width: 1440, height: 720 });
await checkGlassAlignment();
await tool("PDF").click();
await tool("Review").click();
await page.setViewportSize({ width: 1440, height: 900 });
await checkGlassAlignment();
await tool("Files").click();
await plus.click();
await page.getByRole("menuitem", { name: "Word count" }).click();
await tool("Word count").click();
await checkGlassAlignment();
await page.waitForFunction(() => {
  const mask = document.querySelector(".manuscript").style.maskImage;
  const frame = document.querySelector("[data-layer=words] .glass-frame");
  return getComputedStyle(frame).backgroundImage === "none" &&
    decodeURIComponent(mask).includes('fill-opacity=".66"') &&
    getComputedStyle(frame).backdropFilter.includes("blur");
}, null, { timeout: 3000 });
await page.getByTitle("Clear desk", { exact: false }).click();
await page.waitForFunction(() => !window.__clearFrame && !document.querySelector(".manuscript").style.maskImage);
await plus.click();
await page.getByRole("menuitemradio", { name: "Word count" }).click();
await page.emulateMedia({ reducedMotion: "no-preference" });
await tool("Files").click();
await page.waitForFunction(() => document.querySelector("[data-layer=files] .contents")?.style.transform.startsWith("scale("));
await tool("Files").evaluate(button => button.click());
await fileLayer.waitFor({ state: "detached" });
await page.evaluate(() => { window.__nativeGlass = false; });
await tool("Files").evaluate(button => button.click());
await page.waitForFunction(() => {
  const contents = document.querySelector("[data-layer=files] .contents");
  return contents && getComputedStyle(contents).clipPath !== "none";
});
await tool("Files").evaluate(button => button.click());
await tool("Files").evaluate(button => button.click());
await page.waitForFunction(() => document.querySelector("[data-layer=files] .contents")?.style.clipPath === "");
if (!await fileLayer.locator(".material").evaluate(el => getComputedStyle(el).clipPath.startsWith("path("))) {
  throw new Error("missing continuous panel outline");
}
await tool("Files").click();
await fileLayer.waitFor({ state: "detached" });
await tool("Review").click();
const reviewLayer = page.locator("[data-layer=review]");
await page.getByText("Could we define this term?").waitFor();
const reviewWidth = await reviewLayer.evaluate(el => el.offsetWidth);
await page.getByTitle("Make room for Review").click();
await page.waitForTimeout(350);
if (await reviewLayer.evaluate(el => el.offsetWidth) !== reviewWidth || (await source.boundingBox()).x !== initial.x) {
  throw new Error("prioritising a fitted review panel changed its layout");
}
await tool("Review").click();
const scroller = page.locator(".cm-scroller").first();
await scroller.hover();
const canScroll = await scroller.evaluate(el => {
  el.scrollTop = 50;
  const moved = el.scrollTop > 0;
  el.scrollTop = 0;
  return moved && el.clientWidth === el.offsetWidth && getComputedStyle(el).scrollbarWidth === "none";
});
if (!canScroll) throw new Error("expected a scrollable manuscript with no scrollbar gutter");
await tool("Files").click();
await tool("PDF").click();
await page.waitForSelector("[data-layer=pdf] .pdf-page canvas");
await shot("layers");
await page.getByRole("button", { name: "Outline", exact: true }).click();
await page.locator("[data-layer=files]").getByText("Introduction", { exact: true }).waitFor();
await page.getByRole("button", { name: "Files", exact: true }).last().click();
await page.getByTitle("File actions").click();
await page.getByRole("menuitem", { name: "New folder" }).waitFor();
await page.keyboard.press("Escape");
await page.getByTitle("File actions").click();
await page.getByRole("menuitem", { name: "New file", exact: true }).click();
await fileLayer.getByLabel("File name").press("Escape");
await fileLayer.getByRole("button", { name: "Actions for main.tex" }).click();
await fileLayer.getByText("Rename", { exact: true }).click();
await fileLayer.locator("input").press("Escape");
await fileLayer.locator('[title="main.tex"]').click({ button: "right" });
await fileLayer.getByText("Delete…", { exact: true }).click();
await fileLayer.getByText("Cancel", { exact: true }).click();
const beforeVisual = await source.innerText();
await menu("theme:dark");
await fileLayer.locator('[title="figures"]').click();
await fileLayer.locator('[title="figures/leaf.png"]').click();
const inspection = page.locator("dialog[open]");
await inspection.locator("img").waitFor();
if (!await inspection.evaluate(el => {
  const panel = getComputedStyle(el);
  const backdrop = getComputedStyle(el, "::backdrop");
  return panel.backgroundColor === "rgb(255, 255, 255)" && panel.colorScheme === "light" &&
    backdrop.backdropFilter.includes("blur");
})) throw new Error("image preview must stay light and blur the workspace");
await page.keyboard.press("Escape");
await inspection.waitFor({ state: "detached" });
if (await source.innerText() !== beforeVisual || !await fileLayer.isVisible()) throw new Error("image displaced the editor");
await menu("theme:light");
await page.locator(".manuscript-row").getByText("Visual").click();
await page.locator(".visual-section").first().waitFor();
await page.locator(".formula math").first().waitFor();
await page.waitForFunction(() => document.querySelector(".figure-preview")?.naturalWidth > 0);
await shot("layers-visual");
await checkWritingTools();
await page.locator(".figure-preview").first().click();
await inspection.getByRole("button", { name: "Close preview" }).click();
await inspection.waitFor({ state: "detached" });
await page.locator(".formula").first().click();
await page.locator(".formula").waitFor({ state: "hidden" });
await page.locator(".manuscript-row").getByText("Code").click();
if (await source.innerText() !== beforeVisual) throw new Error("switching view changed the source");
await page.locator("[data-layer=pdf] .pdf-pane").hover();
await page.getByTitle("PDF actions").click();
if (await page.getByRole("menuitem", { name: /Fit to|%/ }).count()) throw new Error("manual zoom in Layers");
await page.keyboard.press("Escape");
const both = await source.boundingBox();
if (initial.width !== both.width || initial.x !== both.x) throw new Error("layers moved the manuscript");
await page.getByTitle("Make room for PDF").click();
await page.waitForTimeout(400);
const expanded = await source.boundingBox();
if (expanded.width !== initial.width || expanded.x > initial.x - 150) throw new Error("PDF priority broke source geometry");
await page.waitForSelector("[data-layer=files]", { state: "hidden" });
await tool("Files").click();
await shot("layers-overlay");
await page.getByTitle("Make room for Files").click();
await page.waitForSelector("[data-layer=pdf] canvas");
await page.getByTitle("Restore arrangement").click();
await tool("PDF").click();
await page.waitForSelector("[data-layer=files]");
await page.getByTitle("Clear desk", { exact: false }).click();
await page.waitForFunction(x => document.querySelector(".cm-content").getBoundingClientRect().x === x,
  initial.x, { timeout: 2000 });
await page.locator(".desk .point.joined").first().waitFor({ state: "detached", timeout: 2000 });
await source.focus();
await page.keyboard.press("Meta+z");
if ((await source.innerText()).includes("% Sample")) await page.keyboard.press("Meta+z");
if ((await source.innerText()).includes("% Sample")) throw new Error("lost undo history on layout switch");
await page.setViewportSize({ width: 900, height: 600 });
await menu("theme:light");
await page.evaluate(() => { window.__twoThreads = true; });
await tool("Review").click();
await page.getByText("Could we define this term?").waitFor();
for (const name of ["Reply", "Resolve"]) {
  const action = page.getByRole("button", { name, exact: true });
  if (await action.evaluate(el => getComputedStyle(el).color) !== "rgb(54, 91, 64)") {
    throw new Error(name + " should use the darker green on glass");
  }
}
await shot("layers-compact");
await page.getByTitle("Next thread").click();
await page.getByText("Check the greeting.").waitFor();
await page.getByTitle("Previous thread").click();
await page.getByText("Could we define this term?").waitFor();
await page.locator(".comment-selection").click();
await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
await tool("Review").click();
await page.locator(".commented").filter({ hasText: "Hello" }).click();
await page.getByText("Check the greeting.").waitFor();
await page.evaluate(() => { window.__twoThreads = false; });
await page.getByTitle("Review actions").click();
await page.getByRole("menuitem", { name: /Resolved/ }).click();
await page.getByText("No resolved comments.").waitFor();
await page.keyboard.press("Shift+Escape");
failCompile = true;
await menu("build.compile");
await page.getByText("This project did not compile", { exact: false }).waitFor();
failCompile = false;
await page.keyboard.press("Shift+Escape");
await page.setViewportSize({ width: 1440, height: 900 });
await menu("theme:dark");
await page.waitForTimeout(400);
const grip = await page.locator(".grip").first().boundingBox();
const before = await tool("Files").boundingBox();
await page.mouse.move(grip.x + 20, grip.y + 10);
await page.mouse.down();
await page.mouse.move(grip.x + 20, grip.y + 110, { steps: 8 });
await page.mouse.up();
await page.waitForTimeout(400);
const after = await tool("Files").boundingBox();
if (Math.abs(after.y - before.y - 100) > 1) throw new Error("group did not move: " + JSON.stringify({ before, after }));
await tool("PDF").dragTo(tool("Files"));
await page.waitForTimeout(400);
if ((await tool("PDF").boundingBox()).x !== after.x) throw new Error("PDF did not change sides");
await page.getByTitle("Project menu").click();
await page.getByRole("menuitem", { name: "Rename project" }).click();
await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
await page.getByTitle("Project menu").click();
await page.getByRole("menuitem", { name: "Version history" }).click();
await page.getByRole("dialog").waitFor();
await page.keyboard.press("Escape");
await page.getByTitle("Project menu").click();
await page.getByRole("menuitem", { name: "Classic layout" }).click();
if (!await original.evaluate(el => el.isConnected)) throw new Error("replaced the editor on layout change");
await page.waitForSelector(".pdf-page canvas");
const activeLine = () => page.locator(".cm-activeLine").innerText();
const newLine = async (text) => {
  await page.locator(".cm-content").first().focus();
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.press("Enter");
  if (text) await page.keyboard.type(text);
};
const expectLine = async (label, expected) => {
  const got = (await activeLine()).trim();
  if (got !== expected) throw new Error(`${label}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(got)}`);
  console.log(`ok  ${label}: ${got}`);
};
for (const [typed, expected] of [["(", "()"], ["[", "[]"], ["{", "{}"], ["$", "$$"], ["\\[", "\\[\\]"], ["\\(", "\\(\\)"], ["a (b", "a (b)"], ["\\$", "\\$"]]) {
  await newLine(typed);
  await expectLine(`auto-close ${typed}`, expected);
  // Remove the whole test line, closer included.
  await page.keyboard.press("Meta+ArrowRight");
  await page.keyboard.press("Meta+Shift+ArrowLeft");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
}
await newLine("$x");
await page.keyboard.type("$ ok");
await expectLine("typing the closer steps over it", "$x$ ok");
await newLine("\\[");
await page.keyboard.press("Backspace");
await expectLine("Backspace removes an empty \\[ \\] pair", "");
await newLine("\\secti");
await page.waitForSelector(".cm-tooltip-autocomplete");
await page.keyboard.press("Tab"); // immediately, inside CodeMirror's interaction delay
await page.waitForTimeout(250);
if (!(await activeLine()).includes("\\section{")) throw new Error("Tab did not accept the completion: " + (await activeLine()));
console.log("ok  Tab accepts completion:", (await activeLine()).trim());
await page.keyboard.press("Escape");

// Mouse drag selects text.
await page.click(".cm-content");
await page.keyboard.press("Meta+ArrowUp");
await page.waitForTimeout(150);
const textLine = page.locator(".cm-line", { hasText: "Hello world" }).first();
const lb = await textLine.boundingBox();
await page.mouse.move(lb.x + 4, lb.y + lb.height / 2);
await page.mouse.down();
await page.mouse.move(lb.x + 160, lb.y + lb.height / 2, { steps: 6 });
await page.mouse.up();
await page.locator(".cm-selectionBackground").first().waitFor();
if (!(await page.evaluate(() => window.getSelection().toString())).includes("world")) throw new Error("mouse drag did not select text");
const lineBackground = await textLine.evaluate((line) => getComputedStyle(line).backgroundColor);
if (lineBackground !== "rgba(0, 0, 0, 0)") throw new Error("active line obscures the selection");
console.log("ok  mouse drag selects text");

// Only an explicit confirmation may send a review action, including after sign-in.
await page.evaluate(() => { window.__actions = []; });
const selected = await page.evaluate(() => window.getSelection().toString());
await page.getByTitle("Review", { exact: true }).click();
const panel = await page.getByLabel("Overleaf review").boundingBox();
const editor = await page.locator(".cm-editor").first().boundingBox();
if (panel.x + panel.width > editor.x) throw new Error("review panel should sit left of the editor");
const dialog = page.getByRole("dialog");
const confirm = (name) => dialog.getByRole("button", { name, exact: true }).click();
await page.getByRole("button", { name: "Comment on selection" }).click();
await confirm("Cancel");
if (await page.evaluate(() => window.__actions.length)) throw new Error("cancel posted a comment");
await page.getByRole("button", { name: "Comment on selection" }).click();
await dialog.getByRole("textbox").fill("Sample comment");
await confirm("Post comment");
await dialog.waitFor({ state: "hidden" });
const posted = await page.evaluate(() => window.__actions[0]);
if (posted.text !== selected || posted.path !== "main.tex") throw new Error("wrong comment selection");
await page.evaluate(() => { window.__expired = true; });
await page.getByRole("button", { name: "Reply", exact: true }).click();
await dialog.getByRole("textbox").fill("Sample reply");
await confirm("Post reply");
await confirm("Sign in");
await dialog.getByRole("button", { name: "Post reply" }).waitFor();
if (await page.evaluate(() => window.__actions.length !== 2)) throw new Error("sign-in retried a write");
await confirm("Post reply");
await dialog.waitFor({ state: "hidden" });
const reply = await page.evaluate(() => window.__actions[2]);
if (reply.id !== "thread" || reply.body !== "Sample reply") throw new Error("reply draft lost");
await page.getByTitle("Close review").click();
console.log("ok  comment selection, cancellation and reply after sign-in");

await page.evaluate(() => { window.__offline = true; });
await page.getByTitle("Review", { exact: true }).click();
await page.getByText("Read-only · Last refreshed", { exact: false }).waitFor();
await page.getByText("Could we define this term?").waitFor();
if (await page.getByRole("button", { name: "Reply", exact: true }).isEnabled()) throw new Error("offline reply enabled");
await page.getByText("Updated on Overleaf").first().waitFor({ state: "hidden" });
await shot("cached-review");
await page.evaluate(() => { window.__offline = false; });
await page.getByTitle("Refresh reviews").click();
await page.getByText("Read-only · Last refreshed", { exact: false }).waitFor({ state: "hidden" });
await page.getByTitle("Close review").click();
await page.getByTitle("Version history", { exact: true }).click();
await dialog.getByText("Saved review", { exact: false }).click();
await dialog.getByText("Which regions did you include?", { exact: false }).waitFor();
await dialog.getByText("We measured the effect in three regions.").waitFor();
await shot("version-history");
await dialog.getByLabel("Saved version").selectOption("1783491000000");
await dialog.getByText("Saved review", { exact: false }).waitFor({ state: "detached" });
await confirm("Restore…");
await dialog.locator("li", { hasText: "notes.tex" }).waitFor();
await confirm("Cancel");
if (restored) throw new Error("cancelled restore wrote files");
await confirm("Restore…");
await confirm("Confirm restore");
await dialog.waitFor({ state: "hidden" });
await page.locator(".cm-line:has-text('Restored sample')").waitFor();
if (!restored || await page.evaluate(() => window.__actions.length !== 3)) throw new Error("restore must be local");
console.log("ok  cached review, version comparison, cancellation and local restore");

if (comparisons || syncCount) throw new Error("unexpected background sync");
await page.getByTitle("Sync", { exact: true }).click();
await dialog.getByText("Conflict 1 of 1").waitFor();
if (await dialog.getByText("Review sync").isEnabled()) throw new Error("unresolved sync enabled");
await confirm("Use this Mac’s copy");
await dialog.getByLabel("Resolution 1").fill("The study covered three coastal regions.\n");
await page.getByText("Version restored locally.", { exact: false }).waitFor({ state: "hidden" });
await shot("sync-conflict");
await confirm("Save draft and close");
await dialog.waitFor({ state: "hidden" });
await menu("file.sync");
await dialog.getByText("Local draft", { exact: false }).waitFor();
if (comparisons !== 1 || syncCount) throw new Error("offline draft made a request");
await confirm("Compare again");
await confirm("Review sync");
await confirm("Back");
if (syncCount) throw new Error("preview sent edits");
await confirm("Review sync");
await confirm("Confirm sync");
await dialog.waitFor({ state: "hidden" });
if (syncCount !== 1 || syncDraft) throw new Error("sync not confirmed exactly once");
console.log("ok  manual conflict resolution, offline draft and explicit sync");

const compared = comparisons;
await menu("file.incognito");
await dialog.getByRole("button", { name: "Turn on", exact: true }).click();
await dialog.waitFor({ state: "hidden" });
await page.getByRole("button", { name: "Local only until turned off" }).waitFor();
await menu("file.sync");
await dialog.getByRole("heading", { name: "Incognito editing" }).waitFor();
await dialog.getByRole("button", { name: "Turn off", exact: true }).click();
await dialog.waitFor({ state: "hidden" });
if (paused || comparisons !== compared || syncCount !== 1) throw new Error("incognito reached Overleaf");
console.log("ok  incognito editing replaces Sync and turning it off sends nothing");

// Our own autosave echoed by the file watcher must not look like an external edit.
await newLine("autosaved text");
await page.waitForTimeout(1000); // autosave fires after 600 ms
await page.keyboard.type(" and more typing");
await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
await page.waitForTimeout(800);
if (await page.locator("text=changed on disk").count()) throw new Error("own autosave reported as an external change");
console.log("ok  autosave echo ignored");

// A real external edit (e.g. an AI agent via MCP) is still picked up.
await page.waitForTimeout(1000); // let pending autosaves settle first
written.set("main.tex", (written.get("main.tex") ?? "") + "% edited by an agent\n");
await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
await page.waitForSelector(".cm-line:has-text('edited by an agent')", { timeout: 3000 });
console.log("ok  external edit reloaded into the editor");

// A change on disk while there are unsaved edits asks instead of overwriting.
const conflictTo = async (choice) => {
  await newLine(`my unsaved edit ${choice}`);
  written.set("main.tex", "% rewritten by an agent\n" + (written.get("main.tex") ?? ""));
  await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
  await page.waitForSelector("text=main.tex changed on disk", { timeout: 3000 });
  await page.keyboard.press("Escape");
  if (!await page.getByRole("dialog").isVisible()) throw new Error("Escape resolved a disk conflict");
  await page.waitForTimeout(900); // autosave must stay paused while the dialog is open
  if ((written.get("main.tex") ?? "").includes(`my unsaved edit ${choice}`)) throw new Error("autosave overwrote the disk version during a conflict");
  await page.click(choice === "mine" ? "text=Keep my version" : "text=Load the version on disk");
  await page.waitForTimeout(900);
};
await conflictTo("mine");
if (!(written.get("main.tex") ?? "").includes("my unsaved edit mine")) throw new Error("'Keep my version' did not save");
console.log("ok  conflict: keep my version");
await conflictTo("disk");
if (await page.locator(".cm-line:has-text('my unsaved edit disk')").count()) throw new Error("'Load the version on disk' kept the local edit");
console.log("ok  conflict: load the version on disk");

// Upload of an existing file asks first; "Skip" imports nothing, "Replace" overwrites.
askAnswer = false;
await page.evaluate(() => window.__emit("tauri://drag-drop", { paths: ["/tmp/elsewhere/refs.bib"], position: { x: 10, y: 10 } }));
await page.waitForTimeout(500);
if (imports.length) throw new Error("existing file imported although the user chose Skip");
askAnswer = true;
await page.evaluate(() => window.__emit("tauri://drag-drop", { paths: ["/tmp/elsewhere/refs.bib", "/tmp/elsewhere/new.png"], position: { x: 10, y: 10 } }));
await page.waitForTimeout(500);
if (imports.length !== 1 || imports[0].overwrite !== true || imports[0].names.length !== 2) throw new Error("replace upload: " + JSON.stringify(imports));
console.log("ok  upload asks before replacing existing files");

// The open file deleted on disk while edited: ask instead of recreating it.
await newLine("edit before deletion");
deleted.add("main.tex");
await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
await page.waitForSelector("text=main.tex was deleted", { timeout: 3000 });
await page.click("text=Keep my version");
await page.waitForTimeout(600);
deleted.delete("main.tex");
if (!(written.get("main.tex") ?? "").includes("edit before deletion")) throw new Error("'Keep my version' after deletion did not save");
console.log("ok  deleted-while-edited file asks, then saves");

// Leaving the project or quitting must not bypass a pending disk conflict.
await newLine("kept through the conflict");
written.set("main.tex", "% changed elsewhere\n" + written.get("main.tex"));
await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
await page.waitForSelector("text=main.tex changed on disk", { timeout: 3000 });
for (const id of ["file.close_project", "file.new_project", "app.quit"]) await menu(id);
await page.waitForTimeout(400);
if (exitConfirmed || !exitHeld) throw new Error("quit discarded a pending conflict");
if (!await page.locator(".cm-line:has-text('kept through the conflict')").count()) throw new Error("closing discarded a pending conflict");
await page.click("text=Keep my version");
await page.waitForTimeout(900);
if (!written.get("main.tex").includes("kept through the conflict")) throw new Error("conflict lost the local version");
console.log("ok  leaving is blocked until a disk conflict is resolved");

// Edits and settings pending when another project opens stay with their own project.
const originalMain = written.get("main.tex");
const other = path.join(path.dirname(displayRoot), "other-project");
openDelay = 500;
writes.length = settingsWrites.length = 0;
await newLine("belongs to the first project");
await menu("engine:xelatex");
await menu("file.open");
await page.waitForTimeout(150);
if (!await page.locator("#app").evaluate(el => el.inert)) throw new Error("old editor still accepts input during open");
await page.keyboard.type(" late");
await page.waitForTimeout(1500);
openDelay = 0;
if (openRoot !== other) throw new Error("the second project did not open");
if (writes.some((w) => w.root === other)) throw new Error("an edit was saved into the wrong project");
if (!writes.some((w) => w.content.includes("belongs to the first project"))) throw new Error("switching lost an edit");
if (!settingsWrites.some((w) => w.root !== other && w.engine === "xelatex")) throw new Error("switching lost a settings change");
if (settingsWrites.some((w) => w.root === other && w.engine === "xelatex")) throw new Error("settings were saved into the wrong project");
await menu("file.close_project");
await page.locator(`button[title="${root}"]`).first().evaluate(el => el.click());
await page.waitForSelector(".cm-content");
await page.waitForTimeout(700);
console.log("ok  pending edits and settings stay with their project");

// Deleting the open file right after typing must not bring it back.
await page.getByTitle("chapters", { exact: true }).click();
await page.getByTitle("chapters/method.tex", { exact: true }).click();
await page.waitForTimeout(300);
await newLine("typed before deleting");
deleteDelay = 900;
await page.getByTitle("chapters/method.tex", { exact: true }).click({ button: "right" });
await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
await page.waitForTimeout(1700);
deleteDelay = 0;
if (writesAtDelete === undefined || writes.length !== writesAtDelete || written.has("chapters/method.tex")) throw new Error("autosave recreated a deleted file");
deleted.clear();
await page.evaluate(() => window.__emit("project://changed", { paths: ["chapters/method.tex"] }));
console.log("ok  a deleted file stays deleted");

// "Show in source" follows the compiled document, never a PDF open in the editor.
await page.getByTitle("build", { exact: true }).click();
await page.getByTitle("build/main.pdf", { exact: true }).click();
await menu("layout:editor");
await page.waitForSelector(".pdf-page");
await page.waitForTimeout(300);
await menu("build.sync_to_code");
await page.waitForTimeout(300);
if (inverseCalls) throw new Error("SyncTeX used the PDF open in the editor");
await menu("layout:split");
await page.getByTitle("main.tex", { exact: true }).click();
await page.waitForSelector(".cm-content");
console.log("ok  source lookup ignores PDF figures");

// The Insert menu keeps math such as ${y}^2$ in the selection.
await newLine("x ${y}^2$");
await page.keyboard.press("Shift+Home");
await menu("insert.section");
await page.locator(".cm-line", { hasText: "\\section{x ${y}^2$}" }).waitFor({ timeout: 2000 });
console.log("ok  Insert keeps the selected math");

await page.waitForTimeout(900);
written.set("main.tex", originalMain);
await page.evaluate(() => window.__emit("project://changed", { paths: ["main.tex"] }));
await page.waitForTimeout(500);
}


// SyncTeX forward: put the cursor somewhere and click the → arrow.
await page.click(".cm-content");
await page.click('button[title^="Go to code location in PDF"]');
await page.waitForSelector(".synctex-highlight");
await shot("2-synctex-forward");

// Autocomplete for \ref.
await page.keyboard.press("Meta+ArrowDown");
await page.keyboard.type("\nSee \\ref{");
await page.waitForSelector(".cm-tooltip-autocomplete");
await shot("3-autocomplete-ref");
await page.keyboard.press("Escape");

// Failing compile → logs pane with clickable errors.
failCompile = true;
await page.click('button[title^="Recompile"]');
await page.waitForSelector("text=This project did not compile");
await shot("4-logs-errors");
await page.click("text=chapters/method.tex, line 2");
await shot("5-jump-to-error");
failCompile = false;

// Recompile dropdown.
await page.click('button[aria-label="Compile options"]');
await shot("6-recompile-menu");
await page.keyboard.press("Escape");

// Menu bar: Insert → Section wraps the selection.
await page.click(".cm-content");
await page.keyboard.press("Meta+ArrowDown");
await page.keyboard.type("\nNew heading");
await page.keyboard.press("Shift+Home");
await menu("insert.section");
await page.waitForSelector("text=\\section{New heading}");
console.log("insert.section wrapped the selection");

// Menu bar: Settings… (⌘,) → Shortcuts, then Theme → Light.
await menu("app.settings");
if (!process.env.DOCS) {
  await page.click("text=Appearance");
  const sizes = page.locator("select:has(option[value='28'])");
  for (let i = 0; i < 14; i++) await menu("view.font_bigger");
  if (await sizes.inputValue() !== "28") throw new Error("28px is missing from Appearance");
  await menu("view.font_reset");
  await page.keyboard.press("Escape");
}
await page.click("text=Shortcuts");
await shot("7-settings-shortcuts");
await page.keyboard.press("Escape"); // back to the category list
await page.keyboard.press("Escape");
await page.getByRole("dialog").waitFor({ state: "detached" });
await menu("theme:light");
await shot("8-editor-light");
if (lastMenuSync?.theme !== "light") throw new Error("menu state not synced: " + JSON.stringify(lastMenuSync));

// Menu bar: Project → Word Count.
await menu("build.word_count");
await shot("9-word-count");
await page.keyboard.press("Escape");

// Hide the sidebar with its arrow, then bring it back.
await page.click('button[title^="Hide sidebar"]');
await page.waitForSelector('button[title^="Show sidebar"]');
await shot("10-sidebar-hidden");
await page.click('button[title^="Show sidebar"]');
await page.waitForSelector("text=File outline");
await shot("11-sidebar-shown");

// Find in project replaces after a confirmation; Find in PDF highlights the text layer.
if (!process.env.DOCS) {
  await menu("edit.find_project");
  const search = page.getByRole("dialog", { name: "Find in project" });
  await search.getByLabel("Find in project").fill("Hello world");
  await search.getByRole("button", { name: "Replace 1 in 1 file" }).click();
  await search.getByLabel("Replace with").fill("Hello there");
  await search.getByRole("button", { name: "Replace 1 in 1 file" }).click();
  await search.getByRole("button", { name: "Confirm replace" }).click();
  await page.getByText("Replaced 1 match.", { exact: false }).waitFor();
  if (!written.get("main.tex")?.includes("Hello there")) throw new Error("project replace was not saved");
  await search.getByRole("button", { name: "Close" }).click();
  await page.getByTitle("Find in PDF").click();
  await page.getByLabel("Find in PDF").fill("Introduction");
  await page.locator(".pdf-find-highlight.active").first().waitFor();
  await page.getByLabel("Find in PDF").press("Escape");
  await page.locator(".pdf-find-highlight").first().waitFor({ state: "detached" });
  console.log("ok  find in project and in the PDF");
}

// Project settings are written to the project (.texcraft/settings.json) when they change.
if (!process.env.DOCS) {
  await menu("engine:xelatex");
  await page.waitForTimeout(600);
  if (savedSettings?.engine !== "xelatex") throw new Error("engine change not saved to project settings: " + JSON.stringify(savedSettings));
  await menu("engine:pdflatex");
  console.log("ok  project settings saved");

  // Menus work from the keyboard: arrows move, Escape closes and returns focus.
  await page.click('button[aria-label="Compile options"]');
  await page.waitForSelector('[role="menu"]');
  const firstFocused = await page.evaluate(() => document.activeElement?.getAttribute("role"));
  await page.keyboard.press("ArrowDown");
  const movedTo = await page.evaluate(() => document.activeElement?.textContent?.trim());
  await page.keyboard.press("Escape");
  const back = await page.evaluate(() => document.activeElement?.getAttribute("aria-label"));
  if (!firstFocused?.startsWith("menuitem") || !movedTo || back !== "Compile options") {
    throw new Error(`menu keyboard navigation: ${firstFocused} / ${movedTo} / ${back}`);
  }
  console.log("ok  menus are keyboard accessible");

  // Renaming from the header renames the folder too.
  await page.click('button[title="Rename project"]');
  await page.keyboard.press("Meta+A");
  await page.keyboard.type("renamed-thesis");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  if (renamedTo !== "renamed-thesis") throw new Error("header rename did not rename the folder: " + renamedTo);
  if (!(await page.locator("header >> text=renamed-thesis").count())) throw new Error("header not updated after rename");
  console.log("ok  header rename renames the project folder");
}

// Quit (⌘Q) saves pending edits before exiting.
if (!process.env.DOCS) {
  await page.click(".cm-content");
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.press("Enter");
  await page.keyboard.type("typed right before quitting");
  await menu("app.quit");
  await page.waitForTimeout(300);
  if (!exitConfirmed) throw new Error("quit did not reach confirm_exit");
  // The editor may have another file open by now (an earlier step jumped to an error).
  if (![...written.values()].some((t) => t.includes("typed right before quitting"))) throw new Error("quit lost the last edit");
  console.log("ok  quit saves pending edits first");
}

// Settings and shortcuts open from the dashboard too, and don't reappear later.
if (!process.env.DOCS) {
  await page.click('button[title^="All projects"]');
  await page.getByRole("heading", { name: "Recently opened" }).waitFor();
  await menu("app.settings");
  const settingsDialog = page.getByRole("dialog");
  await settingsDialog.getByRole("button", { name: "Appearance" }).waitFor({ timeout: 2000 });
  if (await settingsDialog.getByRole("button", { name: "Compiler" }).count()) throw new Error("project-only Settings tabs shown on the dashboard");
  await page.keyboard.press("Escape");
  await page.locator("main li button").first().click(); // most recent project (renamed earlier)
  await page.waitForSelector(".cm-content");
  await page.waitForTimeout(600);
  if (await page.locator("h2", { hasText: "Settings" }).count()) throw new Error("Settings popped up after opening a project");
  console.log("ok  settings from the dashboard");
}

// Grammar check: nothing is sent before Send, and a correction is applied only on Accept.
if (!process.env.DOCS) {
  await menu("build.grammar");
  const grammar = page.getByRole("dialog", { name: "Grammar check" });
  await grammar.getByRole("button", { name: "Select all" }).click();
  await grammar.getByRole("button", { name: "Preview" }).click();
  await grammar.getByRole("button", { name: "Send to Claude" }).click();
  await grammar.getByText("Sample reason.").waitFor();
  await grammar.getByRole("button", { name: "Accept" }).click();
  await page.waitForTimeout(800);
  if (!written.get("main.tex")?.includes("\\section{Overview}")) throw new Error("grammar correction was not applied");
  await grammar.getByRole("button", { name: "Close" }).click();
  console.log("ok  grammar check previews, sends and applies one correction");
}

// Verify paper: a build, a preview, then one approved number is changed.
if (!process.env.DOCS) {
  await menu("build.verify");
  const paper = page.getByRole("dialog", { name: "Build/Verify paper" });
  await paper.getByRole("button", { name: "Select all", exact: true }).click();
  await paper.getByRole("button", { name: "Build and preview" }).click();
  await paper.getByRole("button", { name: "Send to Claude" }).click();
  await paper.getByText("1 of 2 sections checked.").waitFor();
  await paper.getByRole("button", { name: "Select all outdated" }).click();
  await paper.getByRole("button", { name: "Apply numerical updates (1)" }).click();
  await paper.getByText("Results changed: run again").waitFor();
  await page.waitForTimeout(500);
  if (!written.get("main.tex")?.includes("one line of text")) throw new Error("number was not updated");
  await paper.getByRole("tab", { name: "Linked results" }).click();
  await paper.getByRole("button", { name: "Figure is current" }).waitFor();
  await paper.getByRole("button", { name: "Add link…" }).click();
  await paper.getByLabel("Name").fill("Sample count");
  await paper.getByLabel("Results file").selectOption("results.csv");
  await paper.getByLabel(/^Column/).selectOption("lines");
  if (await paper.getByRole("button", { name: "Save link" }).isEnabled()) throw new Error("link saved before its value was shown");
  await paper.getByRole("button", { name: "Show value" }).click();
  await paper.getByRole("form", { name: "New link" }).getByRole("status").waitFor();
  await paper.getByRole("button", { name: "Save link" }).click();
  await paper.getByRole("button", { name: "Add link…" }).waitFor();
  await paper.getByRole("button", { name: "Close", exact: true }).click();
  console.log("ok  verify paper previews, reports coverage and applies an approved number");
}

// Research: a check only fills the question, and nothing is sent before Send.
if (!process.env.DOCS) {
  await page.getByTitle("Research", { exact: true }).click();
  const research = page.getByRole("complementary", { name: "Research" });
  await research.getByRole("button", { name: "Alternative explanations" }).click();
  await research.getByRole("button", { name: "Preview" }).click();
  await research.getByRole("group", { name: "Preview" }).waitFor();
  if (await research.getByText("Read section Introduction").count()) throw new Error("research sent before Send");
  await research.getByRole("button", { name: "Send to Claude" }).click();
  await research.getByText("Read section Introduction").waitFor();
  await research.getByText("(not verified)").waitFor();
  await research.getByRole("button", { name: "Numbers against linked results" }).click();
  const numbers = research.getByRole("group", { name: "Numbers against linked results" });
  await numbers.getByRole("button", { name: "Send to Claude" }).click();
  await numbers.getByText("1 of 2 sections checked.").waitFor();
  if (await numbers.getByRole("button", { name: /Apply/ }).count()) throw new Error("research can apply numbers");
  await research.getByRole("button", { name: "Close research" }).click();
  console.log("ok  research previews, then shows reads and checks citations");
}

// AI providers: only the author switches, and signing out asks first.
if (!process.env.DOCS) {
  await page.getByTitle("Research", { exact: true }).click();
  const research = page.getByRole("complementary", { name: "Research" });
  const picker = research.getByTitle("Provider, model and effort");
  await picker.click();
  const choices = page.getByRole("menu");
  await choices.getByText("Grammar and Verify only").waitFor();
  if (!(await choices.getByRole("menuitem", { name: "Sample Flash" }).isDisabled())) {
    throw new Error("research offered a provider without chat");
  }
  await shot("ai-picker");
  await choices.getByRole("menuitem", { name: "GPT Sample" }).click();
  const confirm = page.getByRole("dialog", { name: "Start a new conversation?" });
  await confirm.getByRole("button", { name: "Start new conversation" }).click();
  await picker.filter({ hasText: "Codex · GPT Sample" }).waitFor();
  if (await research.getByText("Read section Introduction").count()) throw new Error("conversation survived a new model");
  await research.getByRole("button", { name: "Close research" }).click();

  await menu("app.settings");
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "AI providers" }).click();
  const settingsDialog = page.getByRole("dialog", { name: "AI providers" });
  const codex = settingsDialog.getByRole("region", { name: "Codex" });
  await codex.getByText("Signed in").click();
  if (await page.getByRole("dialog", { name: "Sign out of Codex?" }).count()) throw new Error("a row's text signs out");
  await codex.getByRole("button", { name: "Sign out" }).click();
  if (signedOut.length) throw new Error("signed out without a warning");
  await page.getByRole("dialog", { name: "Sign out of Codex?" }).getByRole("button", { name: "Sign out" }).click();
  await codex.getByRole("button", { name: "Sign in" }).waitFor();
  await shot("ai-providers");
  await settingsDialog.getByRole("button", { name: "Close", exact: true }).click();
  console.log("ok  ai providers are chosen explicitly and sign-out warns first");
}

// Back to the project dashboard and open a project's ⋮ menu.
await page.click('button[title^="All projects"]');
await page.getByRole("heading", { name: "Recently opened" }).waitFor();
await page.getByText("Underleaf", { exact: true }).waitFor();
await page.locator('button[aria-label^="Actions for"]').first().click();
await shot("12-projects-menu");

await browser.close();
if (errors.length) {
  console.log(`FAILED with ${errors.length} frontend error(s)`);
  process.exit(1);
}
console.log("OK: no frontend errors");
