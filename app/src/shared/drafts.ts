import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import { loadStored, writeStored } from "../lib/persisted";
import { composerDrafts } from "../store/threads";
import type { AttachmentPosition, AttachmentReason, AttachmentView, AttachOutcome, ThreadRef } from "../store/types";
import { showToast } from "../ui/Toast";
import { report } from "./feedback";

const draftRevision = signal(0);
const attachmentRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";

let savingDrafts: Promise<void> | null = Promise.resolve();

type DraftTarget = ThreadRef | null | undefined;

const keyOf = (target: DraftTarget) => (target?.threadId ? composerDrafts.key(target.envId, target.threadId) : null);

export async function restoreDrafts() {
  const result = await loadStored(draftsKey)
    .then((saved) => composerDrafts.restore(saved ?? "{}"))
    .catch(() => "failed" as const);
  if (result === "failed") {
    savingDrafts = null;
    showToast(() => t("composer.draftsUnavailable"), { tone: "error", key: draftsKey, detail: () => t("composer.draftsPaused") });
    return;
  }
  savingDrafts ??= Promise.resolve();
  if (result === "partial") {
    showToast(() => t("composer.draftsPartial"), { tone: "error", key: draftsKey, detail: () => t("composer.draftsKept") });
  }
  refreshDrafts(true);
}

function saveFailed() {
  showToast(() => t("composer.draftSaveFailed"), { tone: "error", key: draftsKey, detail: () => t("composer.draftSaveRetry") });
}

function refreshDrafts(attachments: boolean) {
  batch(() => {
    draftRevision.update((value) => value + 1);
    if (attachments) attachmentRevision.update((value) => value + 1);
  });
}

export function draftsChanged(attachments = true) {
  refreshDrafts(attachments);
  if (!savingDrafts) return;
  const snapshot = composerDrafts.snapshot();
  if (snapshot == null) return saveFailed();
  savingDrafts = savingDrafts.then(() => writeStored(draftsKey, snapshot)).catch(saveFailed);
}

export function draftOf(target: DraftTarget | string): string {
  draftRevision();
  const key = typeof target === "string" ? target : keyOf(target);
  return key ? composerDrafts.text(key) : "";
}

export function draftReferenceOffsets(target: DraftTarget, text: string): ReadonlySet<number> {
  const key = keyOf(target);
  return new Set(key ? composerDrafts.referenceOffsets(key, text) : []);
}

export function draftContext(target: ThreadRef, text: string) {
  return composerDrafts.context(composerDrafts.key(target.envId, target.threadId), text);
}

export type AttachmentEdit = { positions: AttachmentPosition[]; removed: string[] };

export function setDraft(target: DraftTarget | string, text: string, edit?: AttachmentEdit) {
  const key = typeof target === "string" ? target : keyOf(target);
  if (!key) return;
  if (edit) composerDrafts.editAttachments(key, edit.positions, edit.removed);
  composerDrafts.setText(key, text);
  draftsChanged(!text || edit !== undefined);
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

export const threadDraftKey = (target: DraftTarget) => keyOf(target);

export function draftAttachments(key: string | null | undefined): AttachmentView[] {
  attachmentRevision();
  return key ? composerDrafts.attachments(key) : [];
}

const rejections: Record<AttachmentReason, (name: string) => string> = {
  unsupportedType: (name) => t("attachment.rejected.unsupportedType", { name }),
  tooLarge: (name) => t("attachment.rejected.tooLarge", { name }),
  unreadable: (name) => t("attachment.rejected.unreadable", { name }),
  limit: () => t("attachment.rejected.limit"),
  unsupportedByAgent: () => t("attachment.rejected.unsupportedByAgent"),
  unavailable: () => t("attachment.rejected.unavailable"),
  persistFailed: (name) => t("attachment.rejected.persistFailed", { name }),
};

export async function attachToDraft(attach: () => Promise<AttachOutcome>, insert: (added: string[]) => void) {
  const outcome = await attach().catch((): AttachOutcome => ({ added: [], rejected: [], code: "internal" }));
  if (outcome.added.length) {
    insert(outcome.added);
    draftsChanged();
  }
  for (const rejected of outcome.rejected) {
    showToast(() => rejections[rejected.reason](rejected.name), { tone: "error" });
  }
  if (outcome.code) report({ ok: false, code: outcome.code });
}
