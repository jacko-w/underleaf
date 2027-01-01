// What can sit above the desk: one popover, then one decision. Both close what is under them,
// so neither ever stacks.
//
//   openPopover({ id, anchor, label, width, body: () => h(Card, { … }) })
//     `anchor` is the element it belongs to, or a function returning an element or a rectangle
//     (a word in the text, say). It stays beside its anchor and closes if the anchor goes.
//     Opened from a control inside the popover, it takes that popover's place with a way back.
//     Menus are easier with Dropdown.vue, and whole tools with openTool() from desk.ts.
//
//   if (await decide({ title, message, confirm: "Delete", danger: true })) …
//     Only for what must stop the work: something destructive, or sent to someone. Decisions
//     queue. `still` is asked again when a waiting one's turn comes. Decision.vue takes the same
//     queue for a decision with its own fields.
//
//   const off = onEscape(close)   for anything else that Escape should leave first.
import { computed, nextTick, shallowReactive, shallowRef } from "vue";
import type { Tool } from "./layers";

// ---------------------------------------------------------------------------
// Popover
// ---------------------------------------------------------------------------

export interface Box { left: number; top: number; right: number; bottom: number }
type Target = Element | Box | null | undefined;
export type Anchor = Element | (() => Target);

export interface Popover {
  id: string;
  anchor: Anchor;
  label: string;
  width: number;
  /** A list of actions: arrow keys move through it, and choosing one closes it. */
  menu?: boolean;
  /** Renders the content. Tools are rendered from their id instead. */
  body?: () => unknown;
  tool?: Tool;
  /** Leaves the focus where it is, for a card that follows the text. */
  quiet?: boolean;
}

/** `step` has taken the place of `base`, which stays mounted to go back to. */
export const popover = shallowRef<{ base: Popover; step?: Popover } | null>(null);
/** The rendered popover, set by PopoverHost.vue. */
export const popoverElement = shallowRef<HTMLElement | null>(null);

export const currentPopover = computed(() => popover.value?.step ?? popover.value?.base);

export function anchorTarget(anchor: Anchor): Target {
  return typeof anchor === "function" ? anchor() : anchor;
}
function focusTarget(anchor: Anchor) {
  const target = anchorTarget(anchor);
  if (target && "focus" in target) (target as HTMLElement).focus({ preventScroll: true });
}

export function openPopover(next: Popover) {
  if (deciding.value) return;
  const target = anchorTarget(next.anchor);
  const inside = popover.value && target && "nodeType" in target && popoverElement.value?.contains(target);
  popover.value = inside ? { base: popover.value!.base, step: next } : { base: next };
}

export function closePopover(returnFocus = false) {
  const closing = popover.value;
  if (!closing) return;
  popover.value = null;
  if (returnFocus) focusTarget(closing.base.anchor);
}

/** One step back: to the popover this one replaced, or out. */
export function backPopover() {
  const { base, step } = popover.value ?? {};
  if (!base || !step) return closePopover(true);
  popover.value = { base };
  void nextTick(() => focusTarget(step.anchor));
}

/**
 * Below its anchor, or above it if there is no room. Beside a shortcut it starts level with it.
 * It never leaves `area`.
 */
export function placePopover(anchor: Box, size: { width: number; height: number }, area: Box, shortcut: boolean) {
  const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));
  let top = shortcut ? anchor.top - 8 : anchor.bottom + 10;
  if (!shortcut && top + size.height > area.bottom) top = anchor.top - size.height - 10;
  return {
    left: clamp(anchor.left - 16, area.left, area.right - size.width),
    top: clamp(top, area.top, area.bottom - size.height),
  };
}

// ---------------------------------------------------------------------------
// Decisions
// ---------------------------------------------------------------------------

const queue = shallowReactive<symbol[]>([]);
/** The desk, its shortcuts and the menu bar wait while this is set. */
export const deciding = computed(() => queue.length > 0);

/** A place in the queue. Call `leave` when the decision has been taken or no longer applies. */
export function joinQueue() {
  const ticket = Symbol();
  closePopover(true);
  queue.push(ticket);
  return {
    turn: computed(() => queue[0] === ticket),
    leave() {
      const at = queue.indexOf(ticket);
      if (at >= 0) queue.splice(at, 1);
    },
  };
}

export interface Question {
  title: string;
  message?: string;
  /** The button that does it, named for what it does. */
  confirm: string;
  danger?: boolean;
  /** Checked when its turn comes. A question that no longer applies answers no. */
  still?: () => boolean;
}

export const questions = shallowReactive<(Question & { id: number; answer: (yes: boolean) => void })[]>([]);
let asked = 0;

export function decide(question: Question): Promise<boolean> {
  return new Promise(resolve => {
    const entry = {
      ...question,
      id: ++asked,
      answer(yes: boolean) {
        const at = questions.indexOf(entry);
        if (at < 0) return;
        questions.splice(at, 1);
        // The dialog gives its focus back first, so what follows can move it.
        void nextTick(() => resolve(yes));
      },
    };
    questions.push(entry);
  });
}

// ---------------------------------------------------------------------------
// Escape
// ---------------------------------------------------------------------------

const leaving: (() => void)[] = [];

export function onEscape(run: () => void) {
  leaving.push(run);
  return () => {
    const at = leaving.lastIndexOf(run);
    if (at >= 0) leaving.splice(at, 1);
  };
}

/**
 * The only owner of Escape outside a text field or a dialog. It leaves one thing at a time: the
 * popover, whatever asked through onEscape, then a step or panel on the desk.
 */
export function installEscape(desk: { clear: () => boolean; leave: () => boolean }) {
  // Shift–Escape clears the desk wherever the focus is, so it goes before any field.
  const clear = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !event.shiftKey || deciding.value || !desk.clear()) return;
    event.preventDefault();
    event.stopPropagation();
  };
  const leave = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.shiftKey || event.isComposing || deciding.value) return;
    if (popover.value) backPopover();
    else if (event.defaultPrevented) return;
    else if (leaving.length) leaving.at(-1)!();
    else if (!desk.leave()) return;
    event.preventDefault();
  };
  window.addEventListener("keydown", clear, true);
  window.addEventListener("keydown", leave);
  return () => {
    window.removeEventListener("keydown", clear, true);
    window.removeEventListener("keydown", leave);
  };
}
