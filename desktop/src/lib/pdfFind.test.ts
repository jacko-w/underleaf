import { expect, it } from "vitest";
import { findInPage, indexPage } from "./pdfFind";

const item = (str: string, hasEOL = false) => ({ str, hasEOL });

it("matches across items and line ends", () => {
  const page = indexPage([item("The  qu"), item("ick"), item("", true), item("fox")]);
  expect(findInPage(page, "QUICK FOX")).toEqual([{ start: { item: 0, offset: 5 }, end: { item: 3, offset: 3 } }]);
});

it("joins a word hyphenated across a line end", () => {
  expect(indexPage([item("hyphen-", true), item("ated")]).text).toBe("hyphenated");
  expect(indexPage([item("Navier-", true), item("Stokes")]).text).toBe("Navier-Stokes");
});
