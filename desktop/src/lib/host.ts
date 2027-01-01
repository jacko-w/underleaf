// Where a tool's component has been put. Panel.vue lays itself out from this, so a component
// needs it only to close itself or to know which tab it was opened as.
import { inject, type InjectionKey } from "vue";
import type { Side, Tool } from "./layers";

export interface Host {
  readonly id: Tool | null;
  /** `column` is one of Classic's own columns. */
  readonly kind: "panel" | "popover" | "dialog" | "column";
  readonly side: Side | null;
  close(): void;
}

export const hostKey: InjectionKey<Host> = Symbol("host");
const column: Host = { id: null, kind: "column", side: null, close() {} };

export const useHost = () => inject(hostKey, column);
