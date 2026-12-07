import { signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";
import { composerDrafts } from "../store/threads";

const draftRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";

let savingDrafts = Promise.resolve();

export async function restoreDrafts() {
  const saved = await readStored(draftsKey);
  composerDrafts.restore(saved ?? "{}");
  draftRevision.update((value) => value + 1);
}

export function draftsChanged() {
  draftRevision.update((value) => value + 1);
  const snapshot = composerDrafts.snapshot();
  savingDrafts = savingDrafts.then(() => writeStored(draftsKey, snapshot)).catch(() => {});
}

export function draftOf(threadId: string | null): string {
  draftRevision();
  return threadId ? composerDrafts.text(threadId) : "";
}

export function draftReferenceOffsets(threadId: string | null | undefined, text: string): ReadonlySet<number> {
  return new Set(threadId ? composerDrafts.referenceOffsets(threadId, text) : []);
}

export function setDraft(threadId: string | null, text: string) {
  if (!threadId) return;
  composerDrafts.setText(threadId, text);
  draftsChanged();
}

export function appendDraftContext(threadId: string, record: object) {
  const link = composerDrafts.addContext(threadId, record);
  if (link == null) return false;
  draftsChanged();
  return true;
}

export const draftFocusRequested = (threadId: string) => draftFocus() === threadId;
export const requestDraftFocus = (threadId: string) => draftFocus.set(threadId);

export function takeDraftFocus(threadId: string | null | undefined): boolean {
  if (!threadId || draftFocus() !== threadId) return false;
  draftFocus.set(null);
  return true;
}
