import { afterEach, expect, it } from "vitest";
import { nextTick } from "vue";
import {
  backPopover, closePopover, currentPopover, decide, deciding, joinQueue, openPopover, placePopover, popover,
  popoverElement, questions,
} from "./overlay";

const at = { left: 0, right: 10, top: 0, bottom: 10 };
const menu = (id: string, anchor: unknown = () => at) =>
  ({ id, anchor: anchor as () => typeof at, label: id, width: 200 });

afterEach(() => {
  closePopover();
  popoverElement.value = null;
});

it("shows one popover: another takes its place", () => {
  openPopover(menu("first"));
  openPopover(menu("second"));
  expect(currentPopover.value?.id).toBe("second");
  expect(popover.value?.step).toBeUndefined();
});

it("steps in place from a control inside the popover, and back again", () => {
  openPopover(menu("grammar"));
  const control = { nodeType: 1, focus() {} };
  popoverElement.value = { contains: (node: unknown) => node === control } as unknown as HTMLElement;
  openPopover(menu("provider", control));
  expect(currentPopover.value?.id).toBe("provider");
  expect(popover.value?.base.id).toBe("grammar");
  backPopover();
  expect(currentPopover.value?.id).toBe("grammar");
  backPopover();
  expect(popover.value).toBeNull();
});

it("keeps a popover beside its anchor and inside its area", () => {
  const area = { left: 200, right: 900, top: 10, bottom: 890 };
  const size = { width: 300, height: 200 };
  const word = { left: 400, right: 460, top: 300, bottom: 320 };
  expect(placePopover(word, size, area, false)).toEqual({ left: 384, top: 330 });
  // No room below: above it instead.
  expect(placePopover({ ...word, top: 800, bottom: 820 }, size, area, false)).toEqual({ left: 384, top: 590 });
  // A shortcut beyond the page's edge is level with its popover and stays uncovered.
  expect(placePopover({ left: 913, right: 955, top: 240, bottom: 282 }, size, area, true)).toEqual({ left: 600, top: 232 });
});

it("asks one question at a time and closes the popover first", async () => {
  openPopover(menu("actions"));
  const first = joinQueue();
  const second = joinQueue();
  expect(popover.value).toBeNull();
  openPopover(menu("late"));
  expect(popover.value).toBeNull();
  expect([first.turn.value, second.turn.value]).toEqual([true, false]);
  first.leave();
  expect(second.turn.value).toBe(true);
  second.leave();
  expect(deciding.value).toBe(false);
});

it("answers a decision once", async () => {
  const answer = decide({ title: "Delete a.tex?", confirm: "Delete" });
  expect(questions).toHaveLength(1);
  const [question] = questions;
  question.answer(false);
  question.answer(true);
  await nextTick();
  expect(await answer).toBe(false);
  expect(questions).toHaveLength(0);
});
