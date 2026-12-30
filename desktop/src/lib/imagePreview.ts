import { shallowRef } from "vue";
import { ipc } from "./ipc";
import { extension } from "./state";

export const imagePreview = shallowRef<{ path: string; edit?: () => void } | null>(null);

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
