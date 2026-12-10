import { signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";
import { composerDrafts } from "../store/threads";
import type { ThreadRef } from "../store/types";

const draftRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";

let savingDrafts = Promise.resolve();

type DraftTarget = ThreadRef | null | undefined;

const keyOf = (target: DraftTarget) => (target?.threadId ? composerDrafts.key(target.envId, target.threadId) : null);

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

export function draftOf(target: DraftTarget): string {
  draftRevision();
  const key = keyOf(target);
  return key ? composerDrafts.text(key) : "";
}

export function draftReferenceOffsets(target: DraftTarget, text: string): ReadonlySet<number> {
  const key = keyOf(target);
  return new Set(key ? composerDrafts.referenceOffsets(key, text) : []);
}

export function draftContext(target: ThreadRef, text: string) {
  return composerDrafts.context(composerDrafts.key(target.envId, target.threadId), text);
}

export function setDraft(target: DraftTarget, text: string) {
  const key = keyOf(target);
  if (!key) return;
  composerDrafts.setText(key, text);
  draftsChanged();
}

export function appendDraftContext(target: ThreadRef, record: object) {
  const link = composerDrafts.addContext(composerDrafts.key(target.envId, target.threadId), record);
  if (link == null) return false;
  draftsChanged();
  return true;
}

export const draftFocusRequested = (target: DraftTarget) => {
  const key = keyOf(target);
  return key !== null && draftFocus() === key;
};
export const requestDraftFocus = (target: ThreadRef) => draftFocus.set(keyOf(target));

export function takeDraftFocus(target: DraftTarget): boolean {
  const key = keyOf(target);
  if (!key || draftFocus() !== key) return false;
  draftFocus.set(null);
  return true;
}
