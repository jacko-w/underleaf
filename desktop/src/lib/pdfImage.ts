/** Renders one page of a PDF to a PNG. */
export async function renderPdfPage(
  data: Uint8Array,
  { page = 1, maxPixels, maxSide, scale }: { page?: number; maxPixels?: number; maxSide?: number; scale?: number } = {},
): Promise<Blob> {
  const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
  const worker = await import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url");
  pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
  // pdf.js takes ownership of the buffer it is given.
  const task = pdfjs.getDocument({ data: new Uint8Array(data).slice() });
  try {
    const pdfPage = await (await task.promise).getPage(page);
    const { width, height } = pdfPage.getViewport({ scale: 1 });
    const limit = Math.min(
      maxPixels ? Math.sqrt(maxPixels / (width * height)) : Infinity,
      maxSide ? maxSide / Math.max(width, height) : Infinity,
    );
    const viewport = pdfPage.getViewport({ scale: Math.min(scale ?? (maxPixels ? limit : 1), limit) });
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.floor(viewport.width));
    canvas.height = Math.max(1, Math.floor(viewport.height));
    await pdfPage.render({ canvas, viewport }).promise;
    return await new Promise((resolve, reject) =>
      canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error("Could not render the PDF page")), "image/png"));
  } finally {
    await task.destroy();
  }
}
