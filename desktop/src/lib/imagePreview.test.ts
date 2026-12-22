import { EditorState } from "@codemirror/state";
import { afterEach, expect, it, vi } from "vitest";
import { imageUrl } from "./imagePreview";
import { ipc } from "./ipc";
import { state } from "./state";
import { visual } from "./visual";

afterEach(() => {
  vi.restoreAllMocks();
  state.tree = [];
});

it.each([["plot.svg", "image/svg+xml"], ["plot.JPG", "image/jpeg"], ["plot.png", "image/png"]])(
  "loads %s as an image without switching editor files",
  async (path, type) => {
    const original = state.openPath;
    vi.spyOn(ipc, "readBinary").mockResolvedValue(new Uint8Array([1, 2]));
    const create = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:test");
    expect(await imageUrl(path)).toBe("blob:test");
    expect(create).toHaveBeenCalledWith(expect.objectContaining({ type, size: 2 }));
    expect(state.openPath).toBe(original);
  },
);

it("reveals figure source at the cursor without changing the manuscript", () => {
  state.tree = [{ path: "plot.png", name: "plot.png", isDir: false }];
  const doc = "Figure\n\\includegraphics[width=3cm]{plot.png}\nEnd";
  const editor = EditorState.create({ doc, extensions: [visual] });
  expect(editor.field(visual).size).toBe(1);
  const edit = editor.update({ selection: { anchor: doc.indexOf("\\includegraphics") } });
  expect(edit.state.field(visual).size).toBe(0);
  expect(edit.state.doc.toString()).toBe(doc);
});
