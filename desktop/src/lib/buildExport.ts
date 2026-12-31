// Gathers what a Markdown export needs from the project, and writes it out.
import { exportFiles, visibility } from "./exporting";
import { errorMessage, ipc } from "./ipc";
import { toMarkdown, type Figure } from "./markdown";
import { overleaf } from "./overleaf";
import { allFiles, flushSave, state } from "./store";

export interface Draft {
  markdown: string;
  figures: (Figure & { source: Uint8Array })[];
  problems: string[];
  withheld: number;
}

export async function gather(): Promise<Draft> {
  await flushSave();
  const main = state.mainDocument ?? "";
  const files = allFiles(await ipc.getTree());
  const [{ passages, withheld }, aux, review] = await Promise.all([
    visibility.exportPassages(),
    exportFiles.aux(),
    // Offline on purpose: only comments already downloaded.
    overleaf.cachedReview().catch(() => null),
  ]);
  const texts = Object.fromEntries(await Promise.all(files.filter(path => path.endsWith(".tex")).map(async path =>
    [path, (await ipc.readFile(path).catch(() => "")).replace(/\r\n?/g, "\n")] as const)));
  const result = toMarkdown({ main, files, passages, texts, aux: aux.aux, comments: review?.comments ?? [] });
  const problems = [...aux.problems, ...result.problems];
  const figures: Draft["figures"] = [];
  for (const figure of result.figures) {
    try {
      figures.push({ ...figure, source: await ipc.readBinary(figure.path) });
    } catch (error) {
      problems.push(`${figure.path}: ${errorMessage(error)}`);
    }
  }
  return { markdown: result.markdown, figures, problems, withheld };
}

export function sameDraft(a: Draft, b: Draft) {
  const text = (d: Draft) => JSON.stringify([d.markdown, d.problems, d.withheld, d.figures.map(f => [f.path, f.page, f.name, f.referenced])]);
  return text(a) === text(b) && a.figures.every((figure, i) => {
    const other = b.figures[i].source;
    return figure.source.length === other.length && figure.source.every((byte, j) => byte === other[j]);
  });
}

/** The file contents of one figure: images as they are, PDF pages rendered to PNG. */
export async function figureData(figure: Draft["figures"][number]) {
  if (!/\.pdf$/i.test(figure.path)) return figure.source;
  const { renderPdfPage } = await import("./pdfImage");
  const png = await renderPdfPage(figure.source, { page: figure.page, scale: 300 / 72, maxSide: 4096 });
  return new Uint8Array(await png.arrayBuffer());
}

/** Writes figures first and the manuscript last, into names that are all free. */
export async function writeExport(folder: string, markdown: string, figures: { name: string; data: Uint8Array }[]) {
  const outputs = [...figures, { name: "manuscript.md", data: new TextEncoder().encode(markdown) }];
  await exportFiles.check(folder, outputs.map(o => o.name));
  const written: string[] = [];
  try {
    for (const output of outputs) {
      await exportFiles.write(folder, output.name, output.data);
      written.push(output.name);
    }
  } catch (error) {
    throw new Error(`${errorMessage(error)} ${written.length ? `Already written: ${written.join(", ")}.` : "Nothing was written."}`);
  }
}
