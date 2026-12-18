import { afterEach, expect, it, vi } from "vitest";
import { readStored, removeStored, writeStored } from "./storage";

afterEach(() => vi.unstubAllGlobals());

it("reads the newest available preference and clears older copies on save or removal", () => {
  const entries = new Map([["texcraft:theme", "light"], ["localleaf:theme", "dark"]]);
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => entries.get(key) ?? null,
    setItem: (key: string, value: string) => entries.set(key, value),
    removeItem: (key: string) => entries.delete(key),
  });

  expect(readStored("theme")).toBe("dark");
  writeStored("theme", "system");
  expect([...entries]).toEqual([["underleaf:theme", "system"]]);
  entries.set("localleaf:theme", "light");
  removeStored("theme");
  expect(readStored("theme")).toBeNull();
});
