import { json, persisted } from "../../lib/persisted";
import type { ReviewLineCommentView, SubmitReviewView } from "../../store/types";

export type PendingComment = ReviewLineCommentView & { id: string; head: string };
type Draft = { comment: string; summary: string; lines: PendingComment[] };
const empty: Draft = { comment: "", summary: "", lines: [] };

function isLine(value: unknown): value is PendingComment {
  if (!value || typeof value !== "object") return false;
  const line = value as Partial<PendingComment>;
  return typeof line.id === "string" && typeof line.head === "string" && typeof line.body === "string"
    && typeof line.path === "string" && Number.isInteger(line.line) && (line.line ?? 0) > 0
    && (line.startLine == null || (Number.isInteger(line.startLine) && line.startLine > 0 && line.startLine <= (line.line ?? 0)))
    && (line.side === "old" || line.side === "new");
}

const drafts = persisted<Record<string, Draft>>("forge-pr-drafts", {}, json((data) => {
  if (!data || typeof data !== "object" || Array.isArray(data)) return undefined;
  return Object.fromEntries(Object.entries(data).flatMap(([key, value]) => {
    if (!value || typeof value.comment !== "string" || typeof value.summary !== "string" || !Array.isArray(value.lines)) return [];
    return [[key, { comment: value.comment, summary: value.summary, lines: value.lines.filter(isLine) }]];
  }));
}));
const issues = persisted<Record<string, string>>("forge-issue-drafts", {}, json((data) => {
  if (!data || typeof data !== "object" || Array.isArray(data)) return undefined;
  return Object.fromEntries(Object.entries(data).filter((pair): pair is [string, string] => typeof pair[1] === "string"));
}));

export const withReturned = (unsent: string, draft: string | null) => draft?.trim() ? `${unsent}\n\n${draft}` : unsent;

export const reviewDraft = (key: string) => drafts()[key] ?? empty;
export function updateReviewDraft(key: string, update: (draft: Draft) => Draft) {
  drafts.update((saved) => {
    const next = update(saved[key] ?? empty);
    const entries = { ...saved };
    if (next.comment || next.summary || next.lines.length) entries[key] = next;
    else delete entries[key];
    return entries;
  });
}

export async function submitReviewDraft(
  key: string, head: string | null, verdict: SubmitReviewView["verdict"], quick: boolean, send: (change: SubmitReviewView) => Promise<boolean>,
) {
  const saved = reviewDraft(key);
  const body = quick ? "" : saved.summary.trim();
  const lines = quick ? [] : saved.lines;
  if (lines.some((line) => line.head !== head) || (verdict !== "approve" && !body && !lines.length)) return false;
  const comments = lines.map(({ path, line, startLine, side, body }) => ({ path, line, startLine, side, body }));
  if (!await send({ verdict, body, comments })) return false;
  const posted = new Set(lines.map(({ id }) => id));
  if (!quick) updateReviewDraft(key, (draft) => ({
    ...draft, lines: draft.lines.filter(({ id }) => !posted.has(id)), summary: draft.summary === saved.summary ? "" : draft.summary,
  }));
  return true;
}

export const issueDraft = (key: string) => issues()[key] ?? "";
export function setIssueDraft(key: string, body: string) {
  issues.update((saved) => {
    const next = { ...saved };
    if (body) next[key] = body;
    else delete next[key];
    return next;
  });
}

const editDrafts = persisted<Record<string, string>>("forge-pr-editor-drafts", {}, json((data) => {
  if (!data || typeof data !== "object" || Array.isArray(data)) return undefined;
  return Object.fromEntries(Object.entries(data).filter((pair): pair is [string, string] => typeof pair[1] === "string"));
}));

export function reviewEditorDraft(scope: () => string, target: () => string) {
  const key = () => JSON.stringify([scope(), target()]);
  return Object.assign(() => editDrafts()[key()] ?? null, {
    set(value: string | null) {
      const id = key();
      editDrafts.update((saved) => {
        const next = { ...saved };
        if (value === null) delete next[id];
        else next[id] = value;
        return next;
      });
    },
  });
}
