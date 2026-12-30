// Run with BENCH=small or BENCH=large through ui-smoke.mjs against a production build.
import { execFileSync } from "node:child_process";
import { performance } from "node:perf_hooks";

function resources(pid) {
  const rows = execFileSync("ps", ["-axo", "pid=,ppid=,rss=,time="], { encoding: "utf8" })
    .trim().split("\n").map(row => row.trim().split(/\s+/));
  const children = new Set([String(pid)]);
  for (let size = 0; size !== children.size;) {
    size = children.size;
    for (const [id, parent] of rows) if (children.has(parent)) children.add(id);
  }
  let rss = 0, cpu = 0;
  for (const [id, , kb, time] of rows) {
    if (!children.has(id)) continue;
    rss += Number(kb);
    cpu += time.split(":").reduce((sum, part) => sum * 60 + Number(part), 0);
  }
  return { mib: rss / 1024, cpu, processes: children.size };
}

export async function measure(page, url, pid) {
  const result = { size: process.env.BENCH };
  const sample = () => resources(pid);
  let peak = 0;
  const timer = setInterval(() => { peak = Math.max(peak, sample().mib); }, 200);
  try {
    await page.addInitScript(() => {
      const observer = new MutationObserver(() => {
        if (document.querySelector(".cm-line") && !window.editorMs) window.editorMs = performance.now();
        if (document.querySelector(".pdf-page canvas") && window.editorMs) {
          window.pdfMs = performance.now();
          observer.disconnect();
        }
      });
      observer.observe(document, { childList: true, subtree: true });
    });
    await page.goto(url);
    await page.waitForFunction(() => window.pdfMs);
    Object.assign(result, await page.evaluate(() => ({ editorMs: window.editorMs, pdfMs: window.pdfMs })));
    result.openMs = await page.evaluate(() => window.editorMs - window.openStarted);
    await page.waitForTimeout(1200);
    await page.locator(".cm-content").first().focus();
    await page.keyboard.press("Meta+ArrowUp");
    await page.evaluate(() => {
      window.keys = [];
      document.addEventListener("keydown", () => {
        const start = performance.now();
        requestAnimationFrame(() => window.keys.push(performance.now() - start));
      });
    });
    for (let i = 0; i < 80; i++) {
      await page.keyboard.press("a");
      await page.waitForFunction(n => window.keys.length > n, i);
    }
    if (!await page.locator(".cm-line").first().evaluate(el => el.textContent.startsWith("a".repeat(80)))) {
      throw new Error("The editor did not receive all 80 keystrokes");
    }
    const keys = await page.evaluate(() => window.keys.sort((a, b) => a - b));
    result.keyP50 = keys[39];
    result.keyP95 = keys[75];
    const frames = () => page.evaluate(() => new Promise(resolve =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    await page.waitForTimeout(1000);
    const before = sample();
    await page.waitForTimeout(3000);
    result.idlePercent = (sample().cpu - before.cpu) * 100 / 3;
    result.processes = before.processes;
    result.scrollMs = await page.locator(".pdf-page").first().evaluate(async el => {
      const pane = el.parentElement.parentElement;
      const start = performance.now();
      for (let i = 0; i < 30; i++) {
        pane.scrollTop = (pane.scrollHeight - pane.clientHeight) * i / 29;
        await new Promise(requestAnimationFrame);
      }
      if (!pane.scrollTop) throw new Error("PDF did not scroll");
      return performance.now() - start;
    });
    let start = performance.now();
    await page.getByTitle("Review", { exact: true }).evaluate(el => el.click());
    await page.getByText("Could we define this term?").first().waitFor();
    await frames();
    result.reviewMs = performance.now() - start;
    await page.getByTitle("Close review").click();
    start = performance.now();
    await page.evaluate(() => window.__emit("menu://action", "file.sync"));
    await page.getByText("Conflict 1 of 1").waitFor();
    await frames();
    result.syncMs = performance.now() - start;
    result.peakMiB = peak;
    console.log(JSON.stringify(result));
  } finally {
    clearInterval(timer);
  }
}
