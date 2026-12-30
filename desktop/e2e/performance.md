# Local performance checks

Build the frontend with Node 22 and serve the production assets on loopback.
From `desktop`, run `npm ci && npm run build`, then
`npx vite preview --host 127.0.0.1 --port 4173`. In another terminal in
`desktop`, run the following on macOS.

```sh
npx playwright install webkit chromium-headless-shell
for size in small large; do
  BENCH=$size node e2e/ui-smoke.mjs e2e/fixture /tmp/underleaf-bench http://127.0.0.1:4173
  BENCH=$size BENCH_BROWSER=chromium node e2e/ui-smoke.mjs e2e/fixture /tmp/underleaf-bench http://127.0.0.1:4173
done
```

Use the same harness against both builds. Alternate builds and take the
median of at least three fresh browser runs per size. The large case adds
5,000 paragraphs in memory. Both use the fixture PDF, one review thread and
the same sync conflict. All IPC, including compilation and Overleaf, is mocked.

- `editorMs` and `pdfMs` start at navigation and end when the first editor line
  and PDF canvas appear in the DOM. `openMs` starts at the open-project call.
- `keyP50` and `keyP95` measure keydown to the next animation frame for 80
  individual keys. `scrollMs` covers 30 PDF scroll steps at one step per frame.
- `reviewMs` and `syncMs` include opening the panel or dialog, waiting for its
  content and two animation frames. Network time is excluded.
- Use Chromium for process measurements. macOS runs WebKit content outside
  the browser process tree. `peakMiB` sums resident memory every 200 ms and
  can count shared pages more than once. `idlePercent` measures CPU time
  over three seconds, with one core equal to 100%.

For real backup, restore, clean compile and prose-only recompile times, run
the following from the repository root with pdfLaTeX and BibTeX on PATH.
It runs three times per size in temporary projects. To compare an older
revision, copy just the `offline_timings` test into its history test module.

```sh
cargo test --release --locked -p underleaf offline_timings -- --ignored --nocapture
```
