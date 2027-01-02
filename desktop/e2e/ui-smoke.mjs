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
const fileOps = [];
const projectOps = [];
let inverseCalls = 0;
let savedSettings = null;
let renamedTo = null;
// Answer of the native "Replace files?" dialog, and calls to import_files.
let askAnswer = false;
const imports = [];
// Markdown export: the saved selection and the files written.
const exportSelection = new Set();
// The grammar check has a selection of its own. Its text can change, and its answer can wait.
const grammarSelection = new Set();
const grammarSends = [];
let grammarText = "Sample text.";
let grammarAnswer = null;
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
// A collaborator's edit between looking and confirming, and a failing connection.
let overleafMoved = false;
let syncFailure = null;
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
  create_file: ({ path: p }) => void fileOps.push(["file", p]),
  create_folder: ({ path: p }) => void fileOps.push(["folder", p]),
  rename_path: ({ from, to }) => void fileOps.push(["rename", from, to]),
  rename_project_folder: ({ root: from, newName }) => {
    projectOps.push(["rename", newName]);
    return path.join(path.dirname(from), newName);
  },
  overleaf_projects: () => [
    { id: "a", name: "Cooling after sunset: a two-station comparison of clear nights", lastUpdated: 1783500700000 },
    { id: "b", name: "Site exposure notes", lastUpdated: 1783000000000, archived: true },
  ],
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
    if (syncFailure) throw syncFailure;
    return { projectId: "sample", files: [
      { path: "main.tex", version: 7, blocked: null, hasRemote: true,
        base: "The study covered two regions.\n", local: "The study covered three regions.\n",
        remote: "The study covered two coastal regions.\n" },
      { path: "refs.bib", version: 5, blocked: null, hasRemote: true,
        base: "% First edition", local: "% Second edition", remote: "% First edition", ...(overleafMoved && { remote: "% Third edition" }) },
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
    { created: 1783501200000, reviewed: 1783500700000, files: ["chapters/method.tex", "figures/leaf.png", "main.tex", "refs.bib"],
      changes: [{ path: "main.tex", action: "Edited" }, { path: "chapters/method.tex", action: "Added" }] },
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
  visibility_outline: ({ use }) => ({
    revision: "sample",
    warnings: [],
    sections: [
      { id: "intro", level: 2, title: "Introduction", path: "main.tex", line: 10, front: false, blocked: false,
        state: (use === "grammar" ? grammarSelection : exportSelection).has("intro") ? "visible" : "hidden" },
      { id: "results", level: 2, title: "Results", path: "main.tex", line: 21, front: false, blocked: false,
        state: use === "grammar" ? "hidden" : "changed" },
    ],
  }),
  set_visibility: ({ use, ids }) => {
    const selection = use === "grammar" ? grammarSelection : exportSelection;
    selection.clear();
    ids.forEach((id) => selection.add(id));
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
    id: "sample", choice, instructions: "Sample instructions.", input: JSON.stringify([{ id: 0, text: grammarText }]),
    estimatedTokens: 12, withheld: 0,
  }),
  // Two corrections: one on the words Review's comment is about, and one in the heading.
  grammar_send: async ({ id, choice }) => {
    if (id !== "sample") throw new Error("sent something that was not shown");
    grammarSends.push(choice.provider);
    await new Promise((resolve) => { grammarAnswer = resolve; });
    const text = written.get("main.tex") ?? fs.readFileSync(path.join(root, "main.tex"), "utf8");
    return {
      discarded: 0, inputTokens: 20, outputTokens: 5, model: "claude-sample",
      suggestions: [["world", "World", "Sample name."], ["Introduction", "Overview", "Sample reason."]].map(([original, replacement, reason], id) => {
        const from = original === "Introduction" ? text.indexOf("\\section{" + original) + "\\section{".length : text.indexOf(original);
        const to = from + original.length;
        return { id, path: "main.tex", from, to, original, replacement, reason,
          before: text.slice(Math.max(0, from - 24), from), after: text.slice(to, to + 24) };
      }),
    };
  },
  grammar_cancel: () => null,
  remove_result_link: () => null,
  result_links: () => [{
    id: "1", name: "Line count", figure: "fig:leaf", image: "figures/leaf.png", folder: null, path: "results.csv",
    select: { kind: "table", filters: [], column: "lines", statistic: "value" }, units: "", scale: 1, run: "sample run",
    selection: "column lines", value: 2, calculation: "1 row", error: null, stale: true,
  }],
  result_files: () => ["results.csv"],
  result_columns: () => ({ kind: "table", columns: ["lines"], rows: 1 }),
  read_result_link: () => ({ value: 2, calculation: "1 row", coordinates: [] }),
  save_result_link: () => ({ value: 2 }),
  result_figure_current: () => null,
  verify_prepare: ({ choice }) => ({
    id: "numbers", choice, instructions: "Sample instructions.",
    input: "Manuscript:\n[Section: Introduction]\nSample text.\n\nLinked results:\n" + JSON.stringify({ id: "1", name: "Line count", column: "lines" }),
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
            id: 1, section: "Introduction", path: "main.tex", line: 13, before: "Hello ", number: "2",
            after: " lines", status: "verified", reason: null, replacement: null, current: "2", why: "Sample.", link: null,
          }, {
            id: 0, section: "Introduction", path: "main.tex", line: 12, before: "this is ", number: "a",
            after: " line of text", status: "outdated", reason: null, replacement: "one", current: "one",
            why: "Sample.", link: { name: "Line count", file: "results.csv", selection: "column lines",
              calculation: "1 row", figure: "fig:leaf", stale: true },
          }],
          findings: [], discarded: 0, outline: ["Introduction", "Results"], checked: 1, total: 2,
        },
      };
    }
    throw new Error("sent something that was not previewed");
  },
  ai_cancel: () => null,
  chat_folders: () => [],
  chat_sources: (args) => chatSources(args),
  chat_prepare: ({ question, choice, fresh, ...args }) => ({
    id: "question", choice, input: question, fresh, sources: chatSources(args),
  }),
  chat_reset: () => null,
  frontend_log: ({ level, message }) => {
    if (level === "error") errors.push(message);
    console.log(`[frontend:${level}] ${message}`);
  },
};

function chatSources({ sections, attachments }) {
  return {
    sections: sections.map((id) => ({ id, title: "Introduction", text: sampleSection })),
    folders: [], attached: attachments.map(() => ({ text: "Attached sample." })), withheld: 0,
  };
}

const ensureThat = (ok, message) => { if (!ok) throw new Error(message); };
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
        window.__asked = [...window.__asked ?? [], args.choice.provider];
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
        if (window.__review) return window.__cached = structuredClone(window.__review);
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

const circle = name => page.locator(`.point[aria-label="${name}"], .point[aria-label^="${name}, "]`);
const layer = id => page.locator(`[data-layer=${id}]`);
const popover = page.locator(".popover");
const decision = page.locator("dialog.decision[open]");
const clear = page.getByRole("button", { name: "Clear desk" });
const box = locator => locator.evaluate(el => {
  const { left, top, right, bottom, width, height } = el.getBoundingClientRect();
  return { left, top, right, bottom, width, height };
});
const near = (a, b, by = 1) => Math.abs(a - b) <= by;
const ensure = (ok, message) => { if (!ok) throw new Error(message); };
/** Waits until the desk has stopped moving. */
async function settled() {
  await page.evaluate(() => { window.__deskWas = ""; window.__deskSame = 0; });
  await page.waitForFunction(() => {
    const now = [...document.querySelectorAll(".manuscript, .layer")].map(el => {
      const { left, width } = el.getBoundingClientRect();
      return `${el.dataset.layer}:${left}:${width}:${el.querySelector(".inside")?.style.transform}`;
    }).join();
    window.__deskSame = window.__deskWas === now ? window.__deskSame + 1 : 0;
    window.__deskWas = now;
    return window.__deskSame > 2;
  }, null, { polling: 90 });
}
const open = async (name, id) => {
  await circle(name).click();
  await layer(id).waitFor();
  await settled();
};

await menu("theme:dark");
await page.waitForFunction(() => getComputedStyle(document.querySelector(".cm-editor")).backgroundColor === "rgb(23, 39, 33)");
await open("Files", "files");
if (await page.locator(".layered .cm-gutters-before").evaluate(el => getComputedStyle(el).borderRightWidth) !== "0px") {
  throw new Error("unexpected divider beside line numbers");
}
await shot("forest-files");
await circle("Files").click();
await layer("files").waitFor({ state: "detached" });
await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Files");

// The Insert tools work at the caret, whichever host they are in.
async function checkWritingTools() {
  const writing = page.locator(".writing");
  const tab = name => page.locator(".insert-tabs button", { hasText: name });
  const cell = (row, column) => writing.getByLabel(`Row ${row}, column ${column}`, { exact: true });
  await source.focus();
  await page.keyboard.press("Meta+ArrowUp");
  const firstLine = page.locator(".cm-line").first();
  const before = await firstLine.innerText();
  async function undo() {
    await page.keyboard.press("Meta+z");
  }
  async function checkInsertion(tex) {
    await page.waitForSelector(".cm-content:focus");
    if (await firstLine.innerText() !== tex + before) throw new Error("Unexpected insertion: " + await firstLine.innerText());
    await undo();
    if (await firstLine.innerText() !== before) throw new Error("Undo did not restore the line");
  }

  // Symbols keep the panel and the focus, so one can follow another, each its own undo step.
  await menu("insert.symbols");
  await writing.getByLabel("Search symbols").fill("approximately");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector(".cm-line").textContent.includes("approx$$\\approx"));
  ensure(await writing.getByRole("button", { name: "\\approx" }).evaluate(el => el === document.activeElement), "a symbol took the focus away");
  await source.focus();
  await undo();
  if (await firstLine.innerText() !== "$\\approx$" + before) throw new Error("two symbols were not two undo steps");
  await undo();
  if (await firstLine.innerText() !== before) throw new Error("Undo did not remove the symbol");

  await tab("Equation").click();
  await writing.getByLabel("Search symbols").waitFor({ state: "detached" });
  await writing.getByRole("button", { name: "Fraction" }).click();
  await writing.locator(".preview math").waitFor();
  await writing.getByLabel("Equation style").selectOption("inline");
  // What was typed survives another tool taking the side, and Clear desk.
  await menu("build.verify");
  await writing.waitFor({ state: "detached" });
  await menu("insert.equations");
  await page.keyboard.press("Shift+Escape");
  await writing.waitFor({ state: "detached" });
  await menu("insert.equations");
  await writing.locator(".preview math").waitFor();
  await writing.getByRole("button", { name: "Insert equation" }).click();
  await checkInsertion("$\\frac{a}{b}$");

  await menu("insert.citations");
  await writing.getByLabel("Search citations").fill("Knuth 1984");
  await writing.getByRole("button", { name: /Knuth, 1984/ }).click();
  await checkInsertion("\\cite{knuth}");
  await tab("Symbols").click();
  await tab("Cite").click();
  await writing.getByLabel("Search citations").fill("");
  await writing.getByRole("checkbox", { name: "Select knuth" }).check();
  await writing.getByRole("checkbox", { name: "Select example" }).check();
  await writing.getByRole("button", { name: "Insert 2 citations" }).click();
  await checkInsertion("\\cite{knuth,example}");

  await menu("insert.references");
  await writing.getByLabel("Search references").fill("eq:gauss");
  await writing.getByRole("button", { name: /eq:gauss/ }).click();
  await checkInsertion("\\eqref{eq:gauss}");

  await menu("insert.figures");
  await writing.getByRole("button", { name: "Add image…" }).click();
  await page.getByText("Uploaded 1 file").first().waitFor();
  const added = imports.pop();
  if (added.targetDir !== "figures") throw new Error("a new image did not join the others: " + JSON.stringify(added));
  await writing.getByTitle("figures/leaf.png").click();
  await writing.getByLabel("Caption").fill("Another leaf.");
  await writing.getByRole("button", { name: "Insert figure", exact: true }).click();
  await page.locator(".cm-line", { hasText: "fig:leaf-2" }).waitFor();
  await undo();
  if (await firstLine.innerText() !== before) throw new Error("Undo did not remove the figure");

  // A table: Return adds a row, a spreadsheet pastes escaped, and the menus move cells.
  await menu("insert.tables");
  await cell(1, 1).fill("Leaf");
  await cell(3, 1).press("Enter");
  await cell(4, 1).waitFor();
  await cell(2, 1).evaluate(el => {
    const data = new DataTransfer();
    data.setData("text/plain", "Oak\t50%\n");
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  });
  if (await cell(2, 2).inputValue() !== "50\\%") throw new Error("pasted text was not escaped");
  await cell(2, 1).focus();
  await writing.getByRole("button", { name: "Row", exact: true }).click();
  await popover.getByRole("menuitem", { name: "Move up" }).click();
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Row 1, column 1");
  if (await cell(1, 1).inputValue() !== "Oak") throw new Error("the row did not move");
  await writing.getByRole("button", { name: "Column", exact: true }).click();
  await popover.getByRole("menuitemradio", { name: "Align right" }).or(popover.getByRole("menuitem", { name: "Align right" })).click();
  await writing.getByRole("button", { name: "Insert table" }).click();
  await page.locator(".cm-line", { hasText: "Oak & 50" }).waitFor();
  if (!await page.locator(".cm-line", { hasText: "begin{tabular}{rll}" }).count()) throw new Error("the alignment was lost");
  const row = page.locator(".cm-line", { hasText: "Leaf &" });
  await row.click();
  await menu("insert.tables");
  await writing.getByRole("button", { name: "Update table" }).waitFor();
  await cell(1, 2).fill("Draft");
  await writing.getByRole("button", { name: "Discard" }).click();
  if (await cell(1, 2).inputValue() === "Draft") throw new Error("Discard kept the table edits");
  await cell(2, 2).fill("Count");
  // Unused edits come back after Clear desk, wherever the caret has gone.
  await page.keyboard.press("Shift+Escape");
  await writing.waitFor({ state: "detached" });
  await source.focus();
  await page.keyboard.press("Meta+ArrowUp");
  await menu("insert.tables");
  if (await cell(2, 2).inputValue() !== "Count") throw new Error("Clear desk lost the table edits");
  await writing.getByRole("button", { name: "Update table" }).click();
  await page.locator(".cm-line", { hasText: "Leaf & Count" }).waitFor();
  await undo();
  await row.waitFor();
  if (await page.locator(".cm-line", { hasText: "Leaf & Count" }).count()) throw new Error("Undo did not restore the table");
  await undo();
  if (await firstLine.innerText() !== before) throw new Error("Undo did not remove the table");
  await page.keyboard.press("Shift+Escape");
  await writing.waitFor({ state: "detached" });
}
await checkWritingTools();
console.log("ok  insert tools work at the caret and keep their drafts");

// Export: tick a section, check the preview, write into a chosen folder.
await menu("file.export_markdown");
const exported = layer("export");
await exported.getByText("Outline changed. Select again.").waitFor();
await exported.getByRole("checkbox", { name: "Introduction" }).click();
await exported.getByRole("button", { name: "Preview" }).click();
await exported.getByLabel("Markdown preview").getByText("# Introduction").waitFor();
await settled();
if (!await exported.evaluate(el => el.getBoundingClientRect().width > 500)) throw new Error("the preview is not at reading width");
await shot("export-preview");
// Back to the sections; exporting does not need the preview.
await exported.getByRole("button", { name: "Preview", exact: true }).click();
await settled();
await shot("export-sections");
await exported.getByRole("button", { name: "Export…" }).click();
await exported.waitFor({ state: "detached" });
if (exportWrites.join() !== "manuscript.md") throw new Error("unexpected export files: " + exportWrites);
console.log("ok  markdown export");

// The writing measure never changes. Panels use the whole height and make room for one another.
await settled();
const alone = await box(page.locator(".manuscript"));
async function checkPanel(id) {
  const panel = await box(layer(id));
  ensure(panel.top === 12 && panel.bottom === innerHeight - 12, `${id} does not use the full height`);
  ensure(near((await box(page.locator(".manuscript"))).width, alone.width, .1), `${id} re-wrapped the text`);
  return panel;
}
const innerHeight = 900;
await open("Review", "review");
const review = await checkPanel("review");
ensure(near(review.left, 12), "the left panel is not at the window's edge");
await open("PDF", "pdf");
ensure(await layer("review").isVisible(), "a wide window keeps both sides");
await checkPanel("review");
const beside = await checkPanel("pdf");
ensure(near(beside.right, 1440 - 12), "the right panel is not at the window's edge");
await circle("Review").click();
await layer("review").waitFor({ state: "detached" });
await settled();
ensure((await checkPanel("pdf")).width > beside.width + 50, "the PDF did not widen alone");

// The PDF: rounded pages inside the panel, controls on hover, and its place kept while closed.
const proof = page.locator("[data-layer=pdf] .overflow-auto").first();
await page.locator("[data-layer=pdf] .pdf-page canvas").first().waitFor();
async function checkPdfCorners() {
  await page.waitForFunction(() => {
    const panel = document.querySelector("[data-layer=pdf]");
    const sheet = panel?.querySelector(".pdf-page");
    if (!sheet) return false;
    const outer = panel.getBoundingClientRect();
    const inner = panel.querySelector(".bg-pdf.overflow-auto").getBoundingClientRect();
    const at = sheet.getBoundingClientRect();
    return getComputedStyle(sheet).borderRadius === "15px" && Math.abs(inner.left - outer.left - 9) < 1 &&
      Math.abs(inner.top - outer.top - 9) < 1 && Math.abs(outer.right - inner.right - 9) < 1 &&
      Math.abs(outer.bottom - inner.bottom - 9) < 1 && Math.abs(at.width - inner.width) < 1;
  }, null, { timeout: 3000 });
}
await checkPdfCorners();
await proof.evaluate(el => { el.scrollTop = 96; });
await circle("PDF").click();
await settled();
await open("PDF", "pdf");
if (!await proof.evaluate(el => Math.abs(el.scrollTop - 96) < 2 && el.scrollWidth === el.clientWidth)) {
  throw new Error("PDF lost the reading position or gained horizontal scroll");
}
await page.mouse.move(720, 890);
const controls = page.getByLabel("PDF controls");
await page.waitForFunction(() => getComputedStyle(document.querySelector("[aria-label='PDF controls']")).opacity === "0");
await layer("pdf").hover();
await controls.getByTitle("Zoom in").click();
await page.waitForFunction(() => { const el = document.querySelector("[data-layer=pdf] .bg-pdf.overflow-auto"); return el.scrollWidth > el.clientWidth + 20; });
await controls.getByTitle("Zoom", { exact: true }).click();
await popover.getByRole("menuitem", { name: "Fit to width" }).or(popover.getByRole("menuitemradio", { name: "Fit to width" })).click();
await page.waitForFunction(() => { const el = document.querySelector("[data-layer=pdf] .bg-pdf.overflow-auto"); return el.scrollWidth === el.clientWidth; });
// Logs take the page's place, grouped, and Back returns to the same place.
await proof.evaluate(el => { el.scrollTop = 96; });
await layer("pdf").hover();
await controls.getByTitle("Logs").click();
await layer("pdf").getByRole("heading", { name: "Warnings · 1" }).waitFor();
await layer("pdf").getByRole("heading", { name: "Typesetting · 1" }).waitFor();
ensure(!await controls.isVisible(), "the page's controls stayed over the logs");
await shot("pdf-logs");
await layer("pdf").getByRole("button", { name: "Logs", exact: true }).click();
ensure(await proof.evaluate(el => Math.abs(el.scrollTop - 96) < 2), "Back from the logs lost the place");
await layer("pdf").hover();
await shot("pdf-controls");
await controls.getByTitle("PDF actions").click();
await page.waitForFunction(() => getComputedStyle(document.querySelector("[aria-label='PDF controls']")).opacity === "1");
await page.keyboard.press("Escape");
await controls.getByTitle("Enlarge").click();
await settled();
ensure(await page.locator(".manuscript").evaluate(el => el.inert && getComputedStyle(el).visibility === "hidden"), "the enlarged PDF left the text reachable");
await checkPdfCorners();
await layer("pdf").hover();
await controls.getByTitle("Beside text").click();
await settled();
ensure(await page.locator(".manuscript").isVisible(), "the text did not come back");
await clear.click();
await layer("pdf").waitFor({ state: "hidden" });
console.log("ok  panels share the window, and the PDF keeps its place");

// A narrow window: the PDF takes the page's place, and gives way to the tool it replaced.
await page.setViewportSize({ width: 1100, height: 900 });
await settled();
await source.evaluate(el => { el.focus(); });
const wraps = await source.evaluate(el => el.clientWidth);
await open("Review", "review");
await open("PDF", "pdf");
ensure(!await layer("review").count(), "a narrow window shows both panels");
await checkPdfCorners();
ensure((await box(layer("pdf"))).width === 660, "the covering PDF is not the reading width");
await page.keyboard.press("Escape");
await layer("review").waitFor();
await settled();
ensure(await source.evaluate(el => el.clientWidth) === wraps, "covering the page re-wrapped the text");
await page.keyboard.press("Shift+Escape");
await layer("review").waitFor({ state: "detached" });
await page.waitForSelector(".cm-content:focus");
await page.setViewportSize({ width: 1440, height: 900 });
await settled();
console.log("ok  a narrow window reads the PDF in the page's place");

// Left panels: first controls beside the window buttons, content beneath, and nothing above it.
for (const [name, id] of [["Files", "files"], ["Review", "review"], ["Search", "search"], ["Settings", "settings"]]) {
  await open(name, id);
  const row = await box(layer(id).locator(".panel-bar"));
  const panel = await box(layer(id));
  const inset = process.platform === "darwin" ? 86 : 12;
  ensure(near((row.top + row.bottom) / 2, 34) && near(row.left - panel.left, inset) && near(panel.right - row.right, 12),
    `${id} controls are not in the window buttons' row`);
  ensure(await layer(id).locator(".panel-scroll").evaluate(el => getComputedStyle(el).paddingTop) === "46px", `${id} starts lower`);
  const theme = await box(page.locator(".theme-switch"));
  ensure(near(theme.left, 32) && near(theme.bottom, 866), `${id} moved the theme switch`);
  ensure(await page.evaluate(({ left, top }) => !!document.elementFromPoint(left + 20, top + 20)?.closest(".theme-switch"), theme), `${id} covers the theme switch`);
}
// A step has one way back: its button, or Escape.
await layer("settings").getByRole("button", { name: "Appearance" }).click();
await layer("settings").locator(".panel-bar").getByRole("button", { name: "Appearance" }).click();
await layer("settings").getByRole("button", { name: "Editor" }).click();
await page.keyboard.press("Escape");
await layer("settings").getByRole("button", { name: "Appearance" }).waitFor();
await page.keyboard.press("Escape");
await layer("settings").waitFor({ state: "detached" });
console.log("ok  first controls, floating corners and steps back");

await open("Search", "search");
{
  const find = layer("search");
  await find.getByLabel("Find in project").fill("introduction");
  await find.locator("mark").first().waitFor();
  ensure(!await find.getByLabel("Replace with").count(), "Replace should wait to be asked for");
  const hits = await find.locator("mark").count();
  await find.getByRole("button", { name: "Match case" }).click();
  await page.waitForFunction(n => document.querySelectorAll("[data-layer=search] mark").length < n, hits);
  await find.getByRole("button", { name: "Match case" }).click();
  await page.waitForFunction(n => document.querySelectorAll("[data-layer=search] mark").length === n, hits);
  await find.getByLabel("Find in project").fill("is");
  await page.waitForFunction(() => document.querySelectorAll("[data-layer=search] mark").length > 1);
  await find.getByRole("button", { name: "Replace", exact: true }).click();
  await find.getByLabel("Replace with").fill("was");
  const all = await find.getByRole("button", { name: /^Replace \d+ match/ }).innerText();
  await find.getByRole("button", { name: /^Leave out/ }).first().click();
  const fewer = find.getByRole("button", { name: /^Replace \d+ match/ });
  ensure(await fewer.innerText() !== all, "leaving a match out did not change the count");
  await fewer.click();
  await decision.getByRole("button", { name: "Cancel" }).click();
  await find.getByRole("button", { name: "Replace", exact: true }).click();
  await find.getByRole("button", { name: "Whole word" }).click();
  await find.getByLabel("Find in project").fill("zzzz");
  await find.getByText("No matches").waitFor();
  await find.getByRole("button", { name: "Whole word" }).click();
  await find.getByLabel("Find in project").fill("");
}
await circle("Search").click();
await layer("search").waitFor({ state: "detached" });
console.log("ok  project search asks before it replaces");

// One popover: beside its shortcut, over no other, and out of the way of the desk.
await circle("Grammar").click();
await popover.getByText("Share with").waitFor();
const card = await box(popover);
ensure(card.right < (await box(circle("Grammar"))).left, "the popover covers its shortcut");
await popover.getByTitle("Provider, model and effort").click();
await popover.getByRole("menuitem", { name: "Sonnet" }).or(popover.getByRole("menuitemradio", { name: "Sonnet" })).first().waitFor();
ensure(await popover.count() === 1, "popovers stacked");
await page.keyboard.press("Escape");
await popover.getByText("Share with").waitFor();
await circle("Incognito").click();
await popover.getByRole("button", { name: "Turn on", exact: true }).waitFor();
ensure(await popover.count() === 1, "popovers stacked");
await page.keyboard.press("Escape");
await popover.waitFor({ state: "detached" });
await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Incognito");
console.log("ok  one popover, with steps and focus return");

// Grammar: one explicit click sends the chosen sections, and the suggestions are in the text.
{
  const foot = page.locator(".foot");
  const start = popover.getByRole("button", { name: "Check grammar" });
  const wave = word => page.locator(".grammar-issue", { hasText: word });
  const line = text => page.locator(".cm-line", { hasText: text });
  const focused = name => page.waitForFunction(name => document.activeElement?.textContent.trim() === name, name);
  // The marks of Review are in the text too, one of them on the same word.
  await page.evaluate(() => {
    const line = "Hello world, this is a line of text to select with the mouse.";
    window.__review = { projectId: "sample", changes: [], refreshed: 1783500700000, comments: [{
      threadId: "thread", path: "main.tex", line: 13, column: 7, selectedText: "world", resolved: false,
      context: { before: [], line, after: [] },
      messages: [{ id: "note", content: "Could we define this term?", user: { name: "Sam" } }],
    }] };
  });
  await open("Review", "review");
  await layer("review").getByText("Could we define this term?").waitFor();
  await circle("Review").click();
  await layer("review").waitFor({ state: "detached" });

  await circle("Grammar").click();
  await popover.getByRole("checkbox", { name: "Introduction" }).waitFor();
  ensure(!(await popover.getByRole("checkbox", { checked: true }).count()), "a section was chosen before the author chose one");
  ensure(await start.isDisabled(), "a check can start without a section");
  await popover.getByRole("checkbox", { name: "Introduction" }).click();
  await page.waitForFunction(() => !document.querySelector(".popover .btn-primary").disabled);
  await popover.getByRole("button", { name: "View text" }).click();
  await popover.getByText("Sample text.", { exact: true }).waitFor();
  ensure(!/instructions|tokens|\{/i.test(await popover.innerText()), "the request's own form is shown");
  ensure(await popover.count() === 1, "popovers stacked");
  await page.keyboard.press("Escape");
  await focused("View text");
  await shot("grammar-sections");

  // The text is no longer what was shown: nothing goes until the next click.
  grammarText = "Another sample.";
  await start.click();
  await popover.getByText("Your text changed, so nothing was sent.").waitFor();
  ensure(!grammarSends.length, "sent a text that was not shown");
  await start.click();
  await popover.waitFor({ state: "detached" });
  await foot.getByText("Checking…").waitFor();
  ensure(grammarSends.join() === "claude", `one click sent ${grammarSends}`);

  // Stopping drops the answer, and the next check is two clicks.
  await foot.getByRole("button", { name: "Stop checking" }).click();
  grammarAnswer();
  await foot.getByText(/Checking|Stopping/).waitFor({ state: "detached" });
  ensure(!(await page.locator(".grammar-issue").count()), "a stopped check left suggestions");
  await circle("Grammar").click();
  await popover.getByRole("button", { name: "Introduction" }).waitFor();
  await start.click();
  await foot.getByText("Checking…").waitFor();

  // The answer comes while someone is writing.
  await source.focus();
  await page.keyboard.press("Meta+ArrowUp");
  await page.keyboard.type("% ab");
  grammarAnswer();
  const count = foot.getByRole("button", { name: "2 suggestions" });
  await count.waitFor();
  await page.keyboard.type("cd");
  await page.keyboard.press("Enter");
  ensure(!(await popover.count()), "a late answer opened something");
  await line("% abcd").waitFor();
  while (await line("% ab").count()) await page.keyboard.press("Meta+z");
  ensure((await wave("world").innerText()) === "world", "a mark did not move with the text");
  const style = await wave("world").evaluate(el => { const s = getComputedStyle(el); return s.textDecorationStyle + s.textDecorationColor; });
  ensure(style === "wavyrgb(204, 180, 255)", `grammar marks look like ${style}`);

  // A word with a comment: the card first, and the comment from there.
  await wave("world").click();
  await popover.getByText("Sample name.").waitFor();
  await focused("Accept");
  const [word, tip] = [await box(wave("world")), await box(popover)];
  ensure(tip.top >= word.bottom || tip.bottom <= word.top, "the card covers its word");
  await shot("grammar-card");
  await popover.getByRole("button", { name: "Comment" }).click();
  await layer("review").locator(".review-tile.selected").getByText("Could we define this term?").waitFor();
  await settled();
  await shot("grammar-and-review");
  await circle("Review").click();
  await layer("review").waitFor({ state: "detached" });
  await settled();

  // By keyboard: from the count, across, accept, and on to the next. Undo is one step.
  await count.focus();
  await page.keyboard.press("Enter");
  await popover.getByText(/Sample (name|reason)\./).waitFor();
  while (!(await popover.getByText("Sample name.").count())) {
    const was = await popover.innerText();
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction(was => document.querySelector(".popover")?.innerText !== was, was);
  }
  await page.keyboard.press("Enter");
  await line("Hello World").waitFor();
  await popover.getByText("Sample reason.").waitFor();
  await focused("Accept");
  await page.keyboard.press("Escape");
  await popover.waitFor({ state: "detached" });
  await page.waitForSelector(".cm-content:focus");
  await page.keyboard.press("Meta+z");
  await line("Hello world").waitFor();
  ensure(await page.locator(".grammar-issue").count() === 1, "undo took more than the correction");

  // The same marks in Visual mode.
  const mode = name => page.locator(".modes").getByRole("button", { name });
  await mode("Visual").click();
  await wave("Introduction").click();
  await popover.getByText("Sample reason.").waitFor();
  await shot("grammar-visual");
  await popover.getByRole("button", { name: "Dismiss" }).click();
  await popover.waitFor({ state: "detached" });
  await mode("Code").click();
  ensure(!(await page.locator(".grammar-issue").count()), "a dismissed suggestion stayed");
  ensure(!(await page.evaluate(() => window.__actions?.length)), "a correction reached Overleaf");
  await page.evaluate(() => { delete window.__review; });
  console.log("ok  grammar asks once, marks the text, and corrects it in single steps");
}

// Shortcuts: add, drag to the bin, and the keyboard.
const plus = page.getByTitle("Add to desk");
await plus.click();
await popover.getByRole("menuitem", { name: "Word count" }).click();
await circle("Word count").click();
await popover.getByText("Inline equations").waitFor();
await circle("Word count").click();
await popover.waitFor({ state: "detached" });
await circle("Word count").hover();
await page.mouse.down();
const bin = page.getByTitle("Remove shortcut");
await bin.waitFor({ timeout: 2000 });
const target = await bin.boundingBox();
await page.mouse.move(target.x + 20, target.y + 20, { steps: 8 });
await page.mouse.up();
await circle("Word count").waitFor({ state: "detached", timeout: 2000 });
if (await bin.count() || !(await plus.isVisible())) throw new Error("shortcut removal left stale controls");

// Glass: only what floats is native, and panels are opaque.
await menu("app.settings");
await layer("settings").getByRole("button", { name: "Appearance" }).click();
const glass = page.getByRole("switch", { name: "Liquid Glass" });
await glass.click();
if (JSON.parse(await page.evaluate(() => localStorage.getItem("underleaf:settings"))).liquidGlass !== false) {
  throw new Error("glass preference was not saved");
}
// Simulate the native acknowledgement only. AppKit rendering needs a Mac.
await page.evaluate(() => { window.__nativeGlass = true; });
await glass.click();
await page.waitForSelector(".native-glass");
async function checkGlassAlignment() {
  await page.waitForFunction(() => {
    const matches = (el, [x, bottom, w, h]) => {
      const rect = el.getBoundingClientRect();
      // The native origin is at the bottom left.
      return Math.abs(x - rect.left) < 1 && Math.abs(innerHeight - bottom - rect.bottom) < 1 &&
        Math.abs(w - rect.width) < 1 && Math.abs(h - rect.height) < 1;
    };
    const loose = [...document.querySelectorAll(".desk .point:not(.joined)")];
    const button = document.querySelector(".desk .clear");
    return loose.length === window.__glassFrames.length && loose.every(el => window.__glassFrames.some(f => matches(el, f))) &&
      (button ? window.__clearFrame && matches(button, window.__clearFrame) : !window.__clearFrame);
  }, null, { timeout: 3000 });
}
await settled();
await checkGlassAlignment();
ensure(await layer("settings").locator(".skin path").evaluate(el => getComputedStyle(el).fill) === "rgb(38, 62, 53)", "the panel is not opaque");
await page.emulateMedia({ colorScheme: "dark" });
await menu("theme:system");
await page.emulateMedia({ colorScheme: "light" });
await page.waitForFunction(() => window.__glassDark === false &&
  getComputedStyle(document.querySelector(".cm-editor")).backgroundColor === "rgb(255, 255, 255)");
await page.getByRole("button", { name: "Switch to dark mode" }).click();
await page.waitForFunction(() => window.__glassDark === true);
await page.getByRole("button", { name: "Switch to light mode" }).click();
await page.waitForFunction(() => window.__glassDark === false);
await page.emulateMedia({ colorScheme: null });
await page.setViewportSize({ width: 1440, height: 720 });
await settled();
await checkGlassAlignment();
await clear.click();
await layer("settings").waitFor({ state: "detached" });
await checkGlassAlignment();
await page.evaluate(() => { window.__nativeGlass = false; });
await page.setViewportSize({ width: 1440, height: 900 });
await page.locator(".native-glass").waitFor({ state: "detached" });

// The panel and its circle are one outline while it grows, and Reduce Motion skips the growing.
const growth = await circle("Files").evaluate(el => new Promise(resolve => {
  const seen = [];
  const sample = () => {
    const panel = document.querySelector("[data-layer=files]");
    if (panel) seen.push([panel.querySelector(".skin path").getAttribute("d"), panel.querySelector(".inside").style.transform]);
    if (seen.at(-1)?.[1] === "" || seen.length > 300) resolve(seen);
    else requestAnimationFrame(sample);
  };
  el.click();
  sample();
}));
ensure(growth.some(([, scale]) => scale.startsWith("scale(")) && growth.every(([path]) => path.startsWith("M -28") && path.endsWith("Z")) &&
  new Set(growth.map(([path]) => path)).size > 2, "the outline does not grow from its circle");
await circle("Files").click();
await layer("files").waitFor({ state: "detached" });
await page.emulateMedia({ reducedMotion: "reduce" });
await page.waitForFunction(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
await circle("Files").evaluate(el => el.click());
await layer("files").waitFor();
ensure(!await layer("files").locator(".inside").evaluate(el => el.style.transform), "Reduce Motion should show the whole panel immediately");
await page.emulateMedia({ reducedMotion: "no-preference" });
console.log("ok  shortcuts, glass geometry and motion");

const scroller = page.locator(".cm-scroller").first();
if (!await scroller.evaluate(el => {
  el.scrollTop = 50;
  const moved = el.scrollTop > 0;
  el.scrollTop = 0;
  return moved && el.clientWidth === el.offsetWidth && getComputedStyle(el).scrollbarWidth === "none";
})) throw new Error("expected a scrollable manuscript with no scrollbar gutter");

// Files: outline, new items, and the actions of a row, with deletion asked in a decision.
const files = layer("files");
await open("PDF", "pdf");
await shot("layers");
await files.getByRole("region", { name: "Outline" }).getByText("Introduction", { exact: true }).waitFor();
ensure(!await files.getByRole("button", { name: "Outline", exact: true }).count(), "the outline is still a tab");
const newButton = files.getByRole("button", { name: "New", exact: true });
await newButton.click();
await popover.getByRole("menuitem", { name: "New folder" }).waitFor();
await popover.getByRole("menuitem", { name: "Upload…" }).waitFor();
await page.keyboard.press("Escape");
const newFile = files.getByLabel("File name");
await newButton.click();
await popover.getByRole("menuitem", { name: "New file", exact: true }).click();
await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "File name");
await newFile.press("Escape");
await newFile.waitFor({ state: "detached" });
ensure(await files.isVisible() && !fileOps.length, "Escape did more than drop the name");
// A typed name outlasts the panel, and a name in use stays in the field with its reason.
await files.getByRole("button", { name: "Actions for chapters" }).click();
await popover.getByRole("menuitem", { name: "New file" }).click();
await newFile.fill("method.tex");
await newFile.press("Enter");
await files.getByRole("alert").getByText("already used").waitFor();
await newFile.fill("draft");
await circle("Files").click();
await files.waitFor({ state: "detached" });
await open("Files", "files");
ensure(await newFile.inputValue() === "draft", "the name was lost with the panel");
await newFile.fill("limits.tex");
await newFile.press("Enter");
await newFile.waitFor({ state: "detached" });
ensure(JSON.stringify(fileOps.splice(0)) === '[["file","chapters/limits.tex"]]', "the new file went elsewhere");
await files.getByRole("button", { name: "Actions for refs.bib" }).click();
await popover.getByRole("menuitem", { name: "Rename" }).click();
const rename = files.getByLabel("New name for refs.bib");
await rename.fill("other.bib");
await rename.press("Escape");
await files.getByRole("button", { name: "Actions for refs.bib" }).click();
await popover.getByRole("menuitem", { name: "Rename" }).click();
ensure(!fileOps.length, "Escape renamed the file");
await rename.fill("sources.bib");
await rename.press("Enter");
await rename.waitFor({ state: "detached" });
ensure(JSON.stringify(fileOps.splice(0)) === '[["rename","refs.bib","sources.bib"]]', "the file was not renamed");
// The mocked folder does not change, so focus stays with the old row.
await page.waitForFunction(() => document.activeElement?.closest("[data-path]")?.dataset.path === "refs.bib");
// A file can be dragged into a folder.
await files.locator('[title="refs.bib"]').dragTo(files.locator('[title="chapters"]'));
ensure(JSON.stringify(fileOps.splice(0)) === '[["rename","refs.bib","chapters/refs.bib"]]', "dragging did not move the file");
await files.locator('[title="main.tex"]').click({ button: "right" });
await popover.getByRole("menuitem", { name: "Delete…" }).click();
await decision.getByText("Delete main.tex?").waitFor();
ensure(!await popover.count(), "the menu stayed under the decision");
ensure(await decision.getByRole("button", { name: "Cancel" }).evaluate(el => el === document.activeElement), "the decision does not start on Cancel");
await menu("file.sync");
ensure(!await layer("sync").count(), "a menu item acted behind a decision");
await page.keyboard.press("Escape");
await decision.waitFor({ state: "detached" });
ensure(!deleted.size && await files.isVisible(), "Escape did more than cancel");

// A figure opens beside the text, and never over it.
const beforeVisual = await source.innerText();
// Adding an image from Insert left its folder open.
if (!await files.locator('[title="figures/leaf.png"]').count()) await files.locator('[title="figures"]').click();
await files.locator('[title="figures/leaf.png"]').click();
const figure = layer("figure");
await figure.locator("img").waitFor();
if (await source.innerText() !== beforeVisual || !await source.isVisible()) throw new Error("image displaced the editor");
await figure.getByText("A leaf.").waitFor();
await settled();
await figure.getByTitle("Zoom in").click();
ensure(await figure.locator(".view").evaluate(el => el.scrollWidth > el.clientWidth), "the figure did not zoom");
await figure.getByTitle("Fit").click();
ensure((await box(figure)).width > 500 && !await files.isVisible(), "the figure is not large");
await shot("figure");
// Back brings back what the figure covered, and so does closing it.
await figure.getByRole("button", { name: "PDF", exact: true }).click();
await layer("pdf").waitFor();
await files.waitFor();
await figure.waitFor({ state: "detached" });
await settled();
await files.locator('[title="figures/leaf.png"]').click();
await figure.locator("img").waitFor();
await page.keyboard.press("Escape");
await figure.waitFor({ state: "hidden" });
await layer("pdf").waitFor();
await files.locator('[title="figures/leaf.png"]').click();
await figure.locator("img").waitFor();
await menu("theme:light");
await page.locator(".title-row").getByText("Visual").click();
await page.locator(".visual-section").first().waitFor();
await page.locator(".formula math").first().waitFor();
await page.waitForFunction(() => document.querySelector(".figure-preview")?.naturalWidth > 0);
await shot("layers-visual");
await clear.click();
await checkWritingTools();
await page.locator(".figure-preview").first().click();
await figure.getByRole("button", { name: "Edit source" }).click();
await page.waitForSelector(".cm-content:focus");
await clear.click();
await figure.waitFor({ state: "detached" });
await page.locator(".formula").first().click();
await page.locator(".formula").waitFor({ state: "hidden" });
await page.locator(".title-row").getByText("Code").click();
if (await source.innerText() !== beforeVisual) throw new Error("switching view changed the source");
await settled();
ensure(near((await box(page.locator(".manuscript"))).left, alone.left), "the page did not return to the centre");
await source.focus();
await page.keyboard.press("Meta+z");
if ((await source.innerText()).includes("% Sample")) await page.keyboard.press("Meta+z");
if ((await source.innerText()).includes("% Sample")) throw new Error("lost undo history on layout switch");
console.log("ok  files, figures and the visual view");

// Review at the smallest window.
await page.setViewportSize({ width: 900, height: 600 });
await page.evaluate(() => { window.__twoThreads = true; });
const tile = text => page.locator(".review-tile", { hasText: text });
const filterTo = async name => {
  await page.getByTitle("Choose what to show").click();
  await popover.locator("[role^=menuitem]").filter({ hasText: name }).click();
};
await open("Review", "review");
await tile("Could we define this term?").waitFor();
await tile("Check the greeting.").waitFor();
ensure(await page.locator(".review-tile").count() === 2, "Review does not list every open comment");
await circle("Review").locator(".badge").getByText("2").waitFor();
await shot("layers-compact");
ensure(await page.locator(".reviewing .commented").count() === 2, "opening Review did not highlight both comments");
await tile("Could we define this term?").locator(".jump").click();
await page.locator(".commented.selected").getByText("world").waitFor();
ensure(await page.evaluate(() => window.getSelection().isCollapsed), "selecting a comment selected its text");

// Selecting text offers Comment. The draft outlives its panel, and nothing is sent.
const greeting = await box(page.locator(".cm-line", { hasText: "Hello world" }).first());
await page.mouse.move(greeting.left + 200, greeting.top + 12);
await page.mouse.down();
await page.mouse.move(greeting.left + 300, greeting.top + 12, { steps: 6 });
await page.mouse.up();
await page.locator(".comment-selection").click();
await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Add a comment");
await page.keyboard.type("Kept while I look something up");
await page.waitForTimeout(600); // drafts are saved after 400 ms
ensure(reviewDraft?.includes("Kept while I look something up"), "an unsent comment was not saved");
await open("Files", "files");
await open("Review", "review");
ensure(await page.getByLabel("Add a comment").inputValue() === "Kept while I look something up", "replacing Review lost a draft");
await page.getByRole("button", { name: "Post…" }).click();
await decision.getByText("Post comment to Overleaf?").waitFor();
await page.keyboard.press("Escape");
await decision.waitFor({ state: "detached" });
await page.getByRole("button", { name: "Discard" }).click();
ensure(!await page.getByLabel("Add a comment").count(), "Discard kept the draft");
await circle("Review").click();
await layer("review").waitFor({ state: "detached" });
await page.locator(".commented").filter({ hasText: "Hello" }).click();
await page.locator(".review-tile.selected", { hasText: "Check the greeting." }).waitFor();
await settled();

// A busier review: overlapping, unplaced, resolved and in another file, with both kinds of change.
await page.evaluate(() => {
  const line = "Hello world, this is a line of text to select with the mouse.";
  const at = (text, more) => ({ docId: "doc", path: "main.tex", position: 0, line: 13, column: line.indexOf(text) + 1,
    context: { startLine: 13, endLine: 13, before: [], line, after: [] }, ...more });
  const thread = (threadId, text, content, more) => ({ threadId, selectedText: text, resolved: false, ...at(text),
    messages: [{ id: threadId, content, user: { name: "Mira Chen" }, timestamp: 1783500700000 }], ...more });
  const method = "The method is simple: write locally, compile locally.";
  window.__review = { projectId: "sample", cacheFailed: false, refreshed: Date.now(), comments: [
    thread("one", "Hello world", "First of two."), thread("two", "world, this", "Second of two."),
    thread("lost", "gone", "Nowhere to go.", { context: { startLine: 1, endLine: 1, before: [], line: "A line that is gone.", after: [] } }),
    thread("far", "write locally", "In another file.", { path: "chapters/method.tex", line: 2, column: 23,
      context: { startLine: 2, endLine: 2, before: [], line: method, after: [] } }),
    thread("done", "mouse", "Already settled.", { resolved: true }),
  ], changes: [
    { id: "in", kind: "insert", text: "to select", author: { name: "Owen Webb" }, ...at("to select") },
    { id: "out", kind: "delete", text: "long ", author: { name: "Owen Webb" }, ...at("line of") },
  ] };
  window.__actions = [];
});
await page.getByTitle("Review actions").click();
await popover.getByRole("menuitem", { name: "Refresh" }).click();
await tile("Nowhere to go.").getByText("Unplaced").waitFor();
await circle("Review").locator(".badge").getByText("4").waitFor();
ensure(await page.locator(".review-tile").count() === 4, "the count and the list differ");
ensure(await page.locator(".review-insertion").count() && await page.locator(".review-deletion").count() === 1, "changes are not marked");
// Option-Enter goes through the comments that overlap at the caret.
const world = await box(page.locator(".commented .commented").first());
await page.mouse.click((world.left + world.right) / 2, world.top + 8);
const chosen = () => page.locator(".review-tile.selected").innerText();
const overlapping = new Set([await chosen()]);
await page.keyboard.press("Alt+Enter");
await settled();
overlapping.add(await chosen());
ensure(overlapping.size === 2, "Option-Enter did not reach the overlapping comment");
await tile("In another file.").locator(".jump").click();
await page.locator(".commented.selected").getByText("write locally").waitFor();
await page.getByTitle("Review actions").click();
await popover.getByRole("menuitem", { name: "Return to main.tex" }).click();
await page.locator(".commented").first().waitFor();
await filterTo(/Changes · 2/);
await tile("Deletion").locator(".jump").click();
await tile("Deletion").getByRole("button", { name: "Accept" }).click();
await decision.getByRole("button", { name: "Cancel" }).click();
await filterTo(/Resolved · 1/);
await tile("Already settled.").locator(".jump").click();
await tile("Already settled.").getByRole("button", { name: "Reopen" }).waitFor();
await filterTo(/Open · 4/);
await page.getByTitle("Review actions").click();
await popover.getByRole("menuitem", { name: "One at a time" }).click();
ensure(await page.locator(".review-tile").count() === 1, "One at a time shows more than one");
await page.getByTitle("Next", { exact: true }).click();
await page.getByTitle("Review actions").click();
await popover.getByRole("menuitem", { name: "Show all" }).click();
ensure(await page.evaluate(() => !window.__actions.length), "looking at reviews wrote to Overleaf");
await page.evaluate(() => { window.__twoThreads = false; window.__review = undefined; });
await page.keyboard.press("Shift+Escape");
await layer("review").waitFor({ state: "detached" });
console.log("ok  review lists, marks, drafts and filters without writing");

// The last visible line fades, and the caret line always scrolls clear of the fade.
await source.focus();
await page.keyboard.press("Meta+ArrowUp");
for (let i = 0; i < 24; i++) await page.keyboard.press("ArrowDown");
await page.waitForTimeout(100);
ensure((await box(page.locator(".cm-cursor-primary"))).bottom <= (await box(page.locator(".manuscript"))).bottom - 40, "the caret is under the fade");

// A failed compile says so at the foot of the page, and leads to its log.
failCompile = true;
await menu("build.compile");
await page.getByRole("button", { name: "Compile failed" }).click();
await page.getByText("This project did not compile", { exact: false }).waitFor();
await layer("pdf").getByRole("heading", { name: "Errors · 1" }).waitFor();
await settled();
await shot("pdf-failed-logs");
failCompile = false;
await layer("pdf").getByRole("button", { name: "Logs", exact: true }).click();
await layer("pdf").getByRole("button", { name: "Compile failed" }).waitFor();
await shot("pdf-failed-label");
await page.keyboard.press("Shift+Escape");
await page.setViewportSize({ width: 1440, height: 900 });
await menu("theme:dark");
await settled();

const grip = await page.locator(".grip").first().boundingBox();
const before = await circle("Files").boundingBox();
await page.mouse.move(grip.x + 20, grip.y + 10);
await page.mouse.down();
await page.mouse.move(grip.x + 20, grip.y + 110, { steps: 8 });
await page.mouse.up();
await page.waitForTimeout(400);
const after = await circle("Files").boundingBox();
if (Math.abs(after.y - before.y - 100) > 1) throw new Error("group did not move: " + JSON.stringify({ before, after }));
await circle("PDF").dragTo(circle("Files"));
await page.waitForTimeout(400);
if ((await circle("PDF").boundingBox()).x !== after.x) throw new Error("PDF did not change sides");
await plus.click();
await popover.getByRole("menuitem", { name: "Reset shortcuts" }).click();
await page.waitForTimeout(400);
if ((await circle("PDF").boundingBox()).x === after.x) throw new Error("the shortcuts were not reset");

const project = page.getByTitle("Project menu");
await project.click();
await popover.getByRole("menuitem", { name: "Rename project" }).click();
await page.getByLabel("Project name").press("Escape");
if (renamedTo) throw new Error("Escape renamed the project");
await project.click();
await popover.getByRole("menuitem", { name: "Version history" }).click();
const history = layer("history");
await history.getByText("Edited main.tex").waitFor();
await history.getByText("Added method.tex").waitFor();
await settled();
await shot("history-timeline");
await history.locator(".version").first().click();
await history.getByText("We measured the effect in three regions.").waitFor();
await settled();
await shot("history-compare");
// Restore is in the Back row, however long the comparison is.
await history.getByTitle("Version actions").click();
await popover.getByRole("menuitem", { name: "Export a copy…" }).waitFor();
await page.keyboard.press("Escape");
await popover.waitFor({ state: "detached" });
await history.getByRole("button", { name: "Restore…" }).click();
await decision.getByRole("heading", { name: /^Restore the version from .+ at .+\?$/ }).waitFor();
await decision.getByText("notes.tex").waitFor();
await shot("history-restore");
await page.keyboard.press("Escape");
await decision.waitFor({ state: "detached" });
ensure(!restored, "Escape restored a version");
await history.getByRole("button", { name: /Saved comments/ }).click();
await history.getByText("Which regions did you include?", { exact: false }).waitFor();
await page.keyboard.press("Escape");
await page.keyboard.press("Escape");
await history.locator(".version").first().waitFor();
await page.keyboard.press("Escape");
await layer("history").waitFor({ state: "detached" });
await project.click();
await popover.getByRole("menuitem", { name: "Classic layout" }).click();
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
await page.getByTitle("Comment on selection").click();
await page.getByLabel("Add a comment").fill("Sample comment");
await page.getByRole("button", { name: "Post…" }).click();
await confirm("Cancel");
if (await page.evaluate(() => window.__actions.length)) throw new Error("cancel posted a comment");
await page.getByRole("button", { name: "Post…" }).click();
await confirm("Post comment");
await dialog.waitFor({ state: "hidden" });
const posted = await page.evaluate(() => window.__actions[0]);
if (posted.text !== selected || posted.path !== "main.tex" || posted.body !== "Sample comment") throw new Error("wrong comment selection");
await page.getByLabel("Add a comment").waitFor({ state: "detached" });
await page.evaluate(() => { window.__expired = true; });
const noted = page.locator(".review-tile", { hasText: "Could we define this term?" });
await noted.locator(".jump").click();
await noted.getByRole("button", { name: "Reply", exact: true }).click();
await noted.getByRole("textbox").fill("Sample reply");
await noted.getByRole("button", { name: "Post…" }).click();
await confirm("Post reply");
await confirm("Sign in");
await dialog.getByRole("button", { name: "Post reply" }).waitFor();
if (await page.evaluate(() => window.__actions.length !== 2)) throw new Error("sign-in retried a write");
await confirm("Post reply");
await dialog.waitFor({ state: "hidden" });
const reply = await page.evaluate(() => window.__actions[2]);
if (reply.id !== "thread" || reply.body !== "Sample reply") throw new Error("reply draft lost");
await page.getByTitle("Review", { exact: true }).click();
console.log("ok  comment selection, cancellation and reply after sign-in");

await page.evaluate(() => { window.__offline = true; });
await page.getByTitle("Review", { exact: true }).click();
await page.getByText("Read-only · Last checked", { exact: false }).waitFor();
await noted.locator(".jump").click();
if (await noted.getByRole("button", { name: /^(Reply|Resolve)$/ }).count()) throw new Error("offline review can be changed");
await shot("cached-review");
await page.evaluate(() => { window.__offline = false; });
await page.getByRole("button", { name: "Try again" }).click();
await page.getByText("Read-only · Last checked", { exact: false }).waitFor({ state: "hidden" });
await noted.getByRole("button", { name: "Resolve" }).waitFor();
await page.getByTitle("Review", { exact: true }).click();
await page.getByTitle("Version history", { exact: true }).click();
await dialog.locator(".version").first().click();
await dialog.getByText("We measured the effect in three regions.").waitFor();
await shot("version-history");
await dialog.getByRole("button", { name: /Saved comments/ }).click();
await dialog.getByText("Which regions did you include?", { exact: false }).waitFor();
await confirm("Back");
await confirm("Back");
await dialog.locator(".version").nth(1).click();
await dialog.getByRole("button", { name: "Restore…" }).waitFor();
if (await dialog.getByRole("button", { name: /Saved comments/ }).count()) throw new Error("another version kept the comments");
await confirm("Restore…");
const asked = page.locator("dialog.decision[open]");
await asked.locator("li", { hasText: "notes.tex" }).waitFor();
await asked.getByRole("button", { name: "Cancel" }).click();
await asked.waitFor({ state: "detached" });
if (restored) throw new Error("cancelled restore wrote files");
await confirm("Restore…");
await asked.getByRole("button", { name: "Restore", exact: true }).click();
await dialog.first().waitFor({ state: "hidden" });
await page.locator(".cm-line:has-text('Restored sample')").waitFor();
if (!restored || await page.evaluate(() => window.__actions.length !== 3)) throw new Error("restore must be local");
console.log("ok  cached review, version comparison, cancellation and local restore");

if (comparisons || syncCount) throw new Error("unexpected background sync");
const row = name => page.locator(`.row [data-path="${name}"]`);
const gone = locator => locator.waitFor({ state: "detached" });
await page.getByTitle("Sync", { exact: true }).click();
await dialog.getByRole("heading", { name: "Choose a version" }).waitFor();
ensure(await dialog.getByRole("button", { name: "Sync 2 files" }).isDisabled(), "an unsettled conflict could be sent");
await row("main.tex").click();
await page.getByText("The study covered two coastal regions.").waitFor();
await dialog.getByRole("button", { name: "Use yours" }).click();
await dialog.getByRole("button", { name: "Edit together" }).click();
await dialog.getByLabel("Combined text, conflict 1 of 1").fill("The study covered three coastal regions.\n");
await page.getByText("Version restored locally.", { exact: false }).waitFor({ state: "hidden" });
await shot("sync-conflict");
await dialog.getByRole("button", { name: "Close" }).click();
await gone(dialog);
await page.waitForTimeout(500);
ensure(syncDraft?.includes("three coastal"), "the combined text was not saved by itself");

// The same work in Layers, in the one left panel: a list, and a wide comparison.
await page.getByTitle("Layers", { exact: true }).click();
await menu("file.sync");
const syncing = layer("sync");
// It reopens on the file that was being settled.
await syncing.getByLabel("Combined text, conflict 1 of 1").waitFor();
await syncing.getByRole("button", { name: "main.tex" }).click();
await settled();
await syncing.getByRole("button", { name: "Sync 2 files" }).waitFor();
const narrow = (await box(syncing)).width;
await syncing.getByText("Combined", { exact: true }).waitFor();
await row("refs.bib").click();
await settled();
ensure((await box(syncing)).width > narrow + 100, "a comparison did not use the wide measure");
ensure(await syncing.locator("del", { hasText: "First" }).count() && await syncing.locator("ins", { hasText: "Second" }).count(), "the comparison lost a side");
await shot("sync-comparison");
await page.keyboard.press("Escape");
await settled();
ensure(near((await box(syncing)).width, narrow), "going back kept the wide measure");
ensure(await row("refs.bib").evaluate(el => el === document.activeElement), "going back lost the place in the list");
// A file can be left out, and nothing is sent before the decision names it.
await syncing.getByLabel("Sync refs.bib").uncheck();
await syncing.getByRole("button", { name: "Sync 1 file" }).waitFor();
await syncing.getByLabel("Sync refs.bib").check();
await syncing.getByRole("button", { name: "Sync 2 files" }).click();
await decision.getByText("Sync “Sample”?").waitFor();
ensure(await decision.getByText("main.tex").count() === 2 && await decision.getByText("refs.bib").count() === 1, "the decision does not say what goes where");
ensure(await decision.getByRole("button", { name: "Cancel" }).evaluate(el => el === document.activeElement), "the decision does not start on Cancel");
await shot("sync-decision");
await page.keyboard.press("Escape");
await gone(decision);
ensure(!syncCount, "a cancelled sync was sent");
// What is confirmed is compared once more.
overleafMoved = true;
await syncing.getByRole("button", { name: "Sync 2 files" }).click();
await decision.getByRole("button", { name: "Sync with Overleaf" }).click();
await syncing.getByText("nothing was sent", { exact: false }).waitFor();
ensure(!syncCount, "a changed file was sent unseen");
overleafMoved = false;
await syncing.getByTitle("Compare again").click();
await syncing.getByTitle("Compare again").waitFor();
// The session ends, and the work is still there afterwards.
syncFailure = { kind: "signInRequired" };
await syncing.getByTitle("Compare again").click();
await syncing.getByText("session has ended", { exact: false }).waitFor();
syncFailure = null;
await syncing.getByRole("button", { name: "Sign in" }).click();
await syncing.getByText("Combined", { exact: true }).waitFor();
syncFailure = { kind: "timeout" };
await syncing.getByTitle("Compare again").click();
await syncing.getByText("Can’t reach Overleaf", { exact: false }).waitFor();
syncFailure = null;
await syncing.getByRole("button", { name: "Try again" }).click();
await syncing.getByRole("button", { name: "Sync 2 files" }).and(page.locator(":enabled")).click();
await decision.getByRole("button", { name: "Sync with Overleaf" }).click();
await gone(row("main.tex"));
ensure(syncCount === 1 && !syncDraft, "sync not confirmed exactly once");
await syncing.getByRole("heading", { name: "Left as they are" }).waitFor();
console.log("ok  sync list, comparison, saved choices, revalidation, sign-in and one confirmed sync");

// Local only: from the popover, with Sync, its key and the menu all leading to the same step.
await circle("Sync with Overleaf").click();
await gone(syncing);
const compared = comparisons;
await circle("Incognito").click();
await popover.getByRole("button", { name: "Turn on", exact: true }).click();
await gone(popover);
const pill = page.locator(".title-row").getByRole("button", { name: "Local only", exact: true });
await pill.waitFor();
await circle("Sync with Overleaf").click();
await syncing.getByRole("heading", { name: "Local only" }).waitFor();
await circle("Sync with Overleaf").click();
await gone(syncing);
await page.keyboard.press("Meta+Shift+s");
await syncing.getByRole("heading", { name: "Local only" }).waitFor();
await menu("file.sync");
await settled();
await syncing.getByRole("button", { name: "Schedule…" }).click();
await decision.getByText("including edits you make until then", { exact: false }).waitFor();
ensure(await decision.getByText("“Sample”", { exact: false }).count(), "the schedule does not name its project");
await shot("incognito-schedule");
await decision.getByRole("button", { name: "Cancel" }).click();
await gone(decision);
ensure(paused && !paused.releaseAt, "a cancelled schedule was authorised");
await syncing.getByRole("button", { name: "Schedule…" }).click();
await decision.getByRole("button", { name: "Schedule sync" }).click();
await syncing.getByRole("heading", { name: "One sync is scheduled" }).waitFor();
ensure(paused.releaseAt > Date.now(), "the schedule was not saved");
await syncing.getByRole("button", { name: "Cancel schedule" }).click();
await syncing.getByRole("heading", { name: "Sync once at" }).waitFor();
ensure(!paused.releaseAt, "the schedule was not cancelled");
await syncing.getByRole("button", { name: "Turn off", exact: true }).click();
await gone(syncing);
await gone(pill);
ensure(!paused && comparisons === compared && syncCount === 1, "incognito reached Overleaf");
console.log("ok  incognito popover, paused shortcuts, one-time schedule, and turning it off sends nothing");
await menu("theme:dark");
await page.getByTitle("Project menu").click();
await popover.getByRole("menuitem", { name: "Classic layout" }).click();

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
await page.getByRole("menuitem", { name: "Delete…", exact: true }).click();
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
await page.click("text=Keyboard shortcuts");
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
  await search.getByRole("button", { name: "Replace", exact: true }).click();
  await search.getByLabel("Replace with").fill("Hello there");
  await search.getByRole("button", { name: "Replace 1 match" }).click();
  await page.getByRole("dialog", { name: "Replace 1 match?" }).getByRole("button", { name: "Replace" }).click();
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
  const settingsPanel = page.locator("[data-layer=settings]");
  await settingsPanel.getByRole("button", { name: "Appearance" }).waitFor({ timeout: 2000 });
  if (await settingsPanel.getByRole("button", { name: "Compiler" }).count()) throw new Error("project-only Settings tabs shown on the dashboard");
  await page.keyboard.press("Escape");
  await page.locator("main li button").first().click(); // most recent project (renamed earlier)
  await page.waitForSelector(".cm-content");
  await page.waitForTimeout(600);
  if (await page.locator("h2", { hasText: "Settings" }).count()) throw new Error("Settings popped up after opening a project");
  console.log("ok  settings from the dashboard");
}

// Grammar in Classic: the dialog closes, and the text and the status bar have the suggestions.
if (!process.env.DOCS) {
  await menu("build.grammar");
  const grammar = page.getByRole("dialog", { name: "Grammar check" });
  await grammar.getByRole("button", { name: "Introduction" }).waitFor();
  const sends = grammarSends.length;
  await grammar.getByRole("button", { name: "Check grammar" }).click();
  await grammar.waitFor({ state: "detached" });
  while (grammarSends.length === sends) await page.waitForTimeout(20);
  grammarAnswer();
  await page.locator(".grammar-issue", { hasText: "Introduction" }).click();
  const suggestion = page.getByRole("dialog", { name: "Suggestion" });
  await shot("grammar-classic");
  await suggestion.getByRole("button", { name: "Accept" }).click();
  await page.waitForTimeout(800);
  if (!written.get("main.tex")?.includes("\\section{Overview}")) throw new Error("grammar correction was not applied");
  await page.keyboard.press("Escape");
  await suggestion.waitFor({ state: "detached" });
  console.log("ok  grammar in the classic layout");
}

// Verify paper: sections, an explicit send, then one approved number is changed.
if (!process.env.DOCS) {
  await menu("build.verify");
  const paper = page.locator(".classic-dialog");
  await paper.getByRole("button", { name: "Select all", exact: true }).click();
  await paper.getByRole("button", { name: "Continue", exact: true }).click();
  const send = paper.getByRole("button", { name: "Send to Claude" });
  await send.waitFor();
  if (await paper.getByText(/Sample instructions|tokens|"id"/).count()) throw new Error("Verify shows request details");
  await shot("verify-check");
  await paper.getByRole("button", { name: "View text" }).click();
  await paper.getByRole("document", { name: "Text to send" }).getByText("Sample text.").waitFor();
  await paper.getByText("name: Line count").waitFor();
  await paper.getByRole("button", { name: "Back" }).click();
  await send.click();
  await paper.getByText("1 of 2 sections checked.").waitFor();
  const first = await paper.locator("article").first().getAttribute("data-status");
  if (first !== "outdated") throw new Error("what doesn't match is not first: " + first);
  await shot("verify-report");
  if (await paper.getByRole("button", { name: /^Apply/ }).count()) throw new Error("offered to apply nothing");
  await paper.getByRole("button", { name: "Select all outdated" }).click();
  await paper.getByRole("button", { name: "Apply 1 correction" }).click();
  await paper.getByText("Corrections applied.", { exact: false }).waitFor();
  await page.waitForTimeout(500);
  if (!written.get("main.tex")?.includes("one line of text")) throw new Error("number was not updated");
  await paper.getByRole("button", { name: "Linked results" }).click();
  await paper.getByRole("button", { name: "Figure is current" }).waitFor();
  await shot("verify-links");
  await paper.getByRole("button", { name: "Add link…" }).click();
  await paper.getByLabel("Name").fill("Sample count");
  await paper.getByLabel(/^Results file/).selectOption("results.csv");
  await paper.getByLabel(/^Column/).selectOption("lines");
  if (await paper.getByRole("button", { name: "Save link" }).count()) throw new Error("link saved before its value was shown");
  await paper.getByRole("button", { name: "Show value" }).click();
  await paper.getByRole("form", { name: "New link" }).getByRole("status").waitFor();
  await paper.getByRole("button", { name: "Save link" }).click();
  await paper.getByRole("button", { name: "Add link…" }).waitFor();
  await paper.getByRole("button", { name: "Edit Line count" }).click();
  if (await paper.getByLabel("Name").inputValue() !== "Line count") throw new Error("editing lost the link");
  await paper.getByRole("button", { name: "Back" }).click();
  await paper.getByRole("button", { name: "Close", exact: true }).click();
  console.log("ok  verify paper sends on a click, puts mismatches first and applies an approved number");
}

// Ask: nothing goes before Send, one click sends once, and only what is chosen.
if (!process.env.DOCS) {
  exportSelection.clear();
  await page.getByTitle("Ask", { exact: true }).click();
  const ask = page.getByRole("complementary", { name: "Ask" });
  await ask.getByText("Ask about your paper or code").waitFor();
  await ask.getByText("Answers can’t edit your files.").waitFor();
  const asked = () => page.evaluate(() => window.__asked ?? []);
  const send = ask.getByRole("button", { name: "Send" });
  if (!(await send.isDisabled())) throw new Error("Ask can send nothing");

  await ask.getByRole("button", { name: "Sources · No sources" }).waitFor();
  // One click shares the open file, and sends nothing.
  await ask.getByRole("button", { name: "Include main.tex" }).click();
  await ask.getByRole("button", { name: "Sources · 1 source" }).waitFor();
  if ((await asked()).length) throw new Error("including a file sent something");
  await ask.getByRole("button", { name: /^Sources/ }).click();
  await ask.getByRole("button", { name: "Text of Introduction" }).waitFor();
  const [file, section] = [
    await ask.getByRole("checkbox", { name: "main.tex" }).boundingBox(),
    await ask.getByRole("checkbox", { name: /^Introduction/ }).boundingBox(),
  ];
  if (section.x <= file.x) throw new Error("a section is not indented under its file");
  await shot("ask-sources");
  await ask.getByRole("button", { name: "Sources", exact: true }).click();

  const question = ask.getByRole("textbox", { name: "Question" });
  await question.fill("What does the introduction claim?");
  await question.press("Enter");
  if ((await asked()).length) throw new Error("Return sent the question");
  await question.fill("What does the introduction claim?");
  // A draft outlives the panel.
  await ask.getByRole("button", { name: "Close Ask" }).click();
  await page.getByTitle("Ask", { exact: true }).click();
  if ((await question.inputValue()) !== "What does the introduction claim?") throw new Error("the draft was lost");
  await send.dblclick();
  await ask.getByText("(not verified)").waitFor();
  await ask.getByText("Read 1 item").click();
  await ask.getByRole("button", { name: "Read section Introduction" }).waitFor();
  if ((await asked()).join() !== "claude") throw new Error(`one click sent ${await asked()}`);
  if (await ask.getByText(/tokens|Instructions|Preview/).count()) throw new Error("Ask shows request details");

  // A new model only says what the next Send will do.
  await ask.getByRole("button", { name: /Change model$/ }).click();
  const choices = page.getByRole("menu");
  await choices.getByRole("menuitem", { name: "GPT Sample" }).waitFor();
  if (await choices.getByRole("menuitem", { name: "Sample Flash" }).count()) {
    throw new Error("Ask offered a provider without chat");
  }
  await shot("ai-picker");
  const [list, field] = [await choices.boundingBox(), await question.boundingBox()];
  if (list.y + list.height > field.y) throw new Error("the model list covers the message field");
  await page.keyboard.press("Escape");
  if (!(await ask.getByRole("button", { name: /Change model$/ }).evaluate((b) => b === document.activeElement))) {
    throw new Error("Escape did not return to the model button");
  }
  await ask.getByRole("button", { name: /Change model$/ }).click();
  await choices.getByRole("menuitem", { name: "GPT Sample" }).click();
  await question.fill("And the results?");
  await ask.getByText("Starts a new chat with Codex.").waitFor();
  if ((await asked()).length !== 1) throw new Error("choosing a model sent something");
  await shot("ask-new-model");
  await question.press("Meta+Enter");
  await ask.getByText("(not verified)").waitFor();
  if ((await asked()).join() !== "claude,codex") throw new Error("the new model was not asked once");
  if (await ask.getByText("What does the introduction claim?").count()) throw new Error("the chat survived a new model");
  await ask.getByRole("button", { name: "New chat" }).click();
  await ask.getByText("Ask about your paper or code").waitFor();
  await ask.getByRole("button", { name: "Close Ask" }).click();
  console.log("ok  Ask sends once on a click, keeps the draft and starts over for a new model");
}

// AI providers: signing out asks first, and Ask then offers to sign in again.
if (!process.env.DOCS) {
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
  await page.getByTitle("Ask", { exact: true }).click();
  const ask = page.getByRole("complementary", { name: "Ask" });
  await ask.getByRole("button", { name: "Sign in to Codex" }).click();
  await page.getByRole("dialog", { name: "AI providers" }).getByRole("button", { name: "Close", exact: true }).click();
  await ask.getByRole("button", { name: "Close Ask" }).click();
  console.log("ok  sign-out warns first and Ask offers to sign in");
}

// Back to the project dashboard and open a project's ⋮ menu.
await page.click('button[title^="All projects"]');
await page.getByRole("heading", { name: "Recently opened" }).waitFor();
await page.getByText("Underleaf", { exact: true }).waitFor();
await page.locator('button[aria-label^="Actions for"]').first().click();
await shot("12-projects-menu");
if (!process.env.DOCS) {
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const folder = page.getByLabel("Folder name");
  await folder.fill("cooling-notes");
  await folder.press("Escape");
  ensureThat(!projectOps.length, "Escape renamed a recent project");
  await page.locator('button[aria-label^="Actions for"]').first().click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await folder.fill("cooling-notes");
  await folder.press("Enter");
  await page.getByText("cooling-notes", { exact: true }).waitFor();
  await page.waitForFunction(() => document.activeElement?.getAttribute("data-root")?.endsWith("/cooling-notes"));
  ensureThat(JSON.stringify(projectOps) === '[["rename","cooling-notes"]]', "the project was not renamed once");
  await page.getByRole("button", { name: "New project" }).click();
  await page.getByLabel("Project name").press("Escape");
  await page.getByLabel("Project name").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Open from Overleaf…" }).click();
  const overleafPanel = page.locator("[data-layer=overleaf]");
  await overleafPanel.getByLabel("Search Overleaf projects").fill("site");
  await overleafPanel.getByRole("button", { name: /Site exposure notes/ }).click();
  await overleafPanel.getByRole("button", { name: /Link an existing folder/ }).waitFor();
  await page.keyboard.press("Escape");
  await overleafPanel.getByRole("button", { name: /Site exposure notes/ }).waitFor();
  await page.keyboard.press("Escape");
  await overleafPanel.waitFor({ state: "detached" });
  console.log("ok  projects rename in place and open from Overleaf step by step");
}

await browser.close();
if (errors.length) {
  console.log(`FAILED with ${errors.length} frontend error(s)`);
  process.exit(1);
}
console.log("OK: no frontend errors");
