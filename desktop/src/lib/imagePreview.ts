import { shallowRef } from "vue";
import { ipc } from "./ipc";
import { openTool } from "./desk";
import { extension } from "./state";

interface Figure { path: string; edit?: () => void }
export const imagePreview = shallowRef<Figure | null>(null);

/** Opens an image beside the text, with a way to its source if it came from there. */
export function showFigure(figure: Figure) {
  imagePreview.value = figure;
  openTool("figure");
}

export async function imageUrl(path: string) {
  const ext = extension(path);
  const type = ext === "svg" ? "image/svg+xml" : ext === "jpg" ? "image/jpeg" : "image/" + ext;
  const data = await ipc.readBinary(path);
  if (ext === "pdf") {
    const { renderPdfPage } = await import("./pdfImage");
    return URL.createObjectURL(await renderPdfPage(data, { maxPixels: 2_000_000 }));
  }
  return URL.createObjectURL(new Blob([data as Uint8Array<ArrayBuffer>], { type }));
}
