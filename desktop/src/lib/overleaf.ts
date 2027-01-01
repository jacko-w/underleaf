import { invoke } from "@tauri-apps/api/core";

export interface AuthStatus {
  signedIn: boolean;
  account: string | null;
  projects: number | null;
}

export interface OverleafProject {
  id: string;
  name: string;
  lastUpdated: string;
  archived: boolean | null;
  trashed: boolean | null;
}

interface Author {
  name: string | null;
  first_name: string | null;
  last_name: string | null;
}

interface ReviewLocation {
  docId: string;
  path: string;
  position: number;
  line: number;
  column: number;
  context: {
    startLine: number;
    endLine: number;
    before: string[];
    line: string;
    after: string[];
  } | null;
}

export interface CommentThread extends ReviewLocation {
  threadId: string;
  selectedText: string;
  resolved: boolean;
  messages: { id: string; content: string; user: Author | null; timestamp?: number | string | null }[];
}

export interface TrackedChange extends ReviewLocation {
  id: string;
  kind: "insert" | "delete";
  text: string;
  author: Author;
  timestamp?: string | null;
}

export interface Review {
  refreshed: number;
  cacheFailed: boolean;
  projectId: string;
  comments: CommentThread[];
  changes: TrackedChange[];
}

export type ReviewAction =
  | { kind: "add"; path: string; position: number; text: string; body: string }
  | { kind: "reply"; id: string; body: string }
  | { kind: "resolve" | "reopen" | "accept" | "reject"; id: string };

export type OverleafError =
  | { kind: "syncInterrupted"; completed: number; reason: OverleafError }
  | { kind: "setup" | "folder"; message: string }
  | { kind: "signInRequired" | "noProject" | "unlinked" | "incognito" | "timeout" | "selectionMismatch" }
  | { kind: "failed"; command: string; code: number | null }
  | { kind: "invalidResponse"; command: string; version: string | null; code: number; line: number; column: number };

export const overleaf = {
  status: () => invoke<AuthStatus>("overleaf_status"),
  signIn: () => invoke<AuthStatus>("overleaf_sign_in"),
  projects: () => invoke<OverleafProject[]>("overleaf_projects"),
  checkout: (root: string, project: Pick<OverleafProject, "id" | "name">, action: "pull" | "link") =>
    invoke<void>("overleaf_checkout", { root, link: { projectId: project.id, projectName: project.name }, action }),
  applyReview: (projectId: string, action: ReviewAction) =>
    invoke<void>("overleaf_review_action", { projectId, action }),
  cachedReview: () => invoke<Review | null>("cached_review"),
  review: () => invoke<Review>("overleaf_review"),
};
