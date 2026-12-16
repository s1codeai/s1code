import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import { latestWrite, loadStored, writeStored } from "../lib/persisted";
import { composerDrafts } from "../store/threads";
import type { AttachmentPosition, AttachmentReason, AttachmentView, AttachOutcome, ThreadRef, UploadView } from "../store/types";
import { showToast } from "../ui/Toast";
import { failureText } from "./failures";
import { report } from "./feedback";

const draftRevision = signal(0);
const attachmentRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";

let savingDrafts = true;
const save = latestWrite(saveFailed);

type DraftTarget = ThreadRef | null | undefined;

const keyOf = (target: DraftTarget) => (target?.threadId ? composerDrafts.key(target.envId, target.threadId) : null);

export async function restoreDrafts() {
  const result = await loadStored(draftsKey)
    .then((saved) => composerDrafts.restore(saved ?? "{}"))
    .catch(() => "failed" as const);
  if (result === "failed") {
    savingDrafts = false;
    showToast(() => t("composer.draftsUnavailable"), { tone: "error", key: draftsKey, detail: () => t("composer.draftsPaused") });
    return;
  }
  savingDrafts = true;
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
  saveDrafts();
}

composerDrafts.onChanged(saveDrafts);

function saveDrafts() {
  if (!savingDrafts) return;
  void save(async () => {
    if (!savingDrafts) return;
    const snapshot = composerDrafts.snapshot();
    if (snapshot == null) return saveFailed();
    await writeStored(draftsKey, snapshot);
  });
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
  folder: (name) => t("attachment.rejected.folder", { name }),
  tooLarge: (name) => t("attachment.rejected.tooLarge", { name }),
  unreadable: (name) => t("attachment.rejected.unreadable", { name }),
  limit: () => t("attachment.rejected.limit"),
  backlog: () => t("attachment.rejected.backlog"),
  unsupportedByAgent: () => t("attachment.rejected.unsupportedByAgent"),
  unavailable: () => t("attachment.rejected.unavailable"),
  persistFailed: (name) => t("attachment.rejected.persistFailed", { name }),
  diskFull: () => t("attachment.rejected.diskFull"),
  quota: () => t("attachment.rejected.quota"),
};

export function uploadFailure(upload: UploadView, name: string): string {
  return upload.reason ? rejections[upload.reason](name) : failureText(upload.code);
}

export function rejectAttachment(reason: AttachmentReason, name: string) {
  showToast(() => rejections[reason](name), { tone: "error" });
}

export function attachToDraft(outcome: AttachOutcome, insert: (added: string[]) => void) {
  const added = outcome.ids.filter((id) => id !== null);
  if (added.length) {
    insert(added);
    draftsChanged();
  }
  for (const rejected of outcome.rejected) rejectAttachment(rejected.reason, rejected.name);
  if (outcome.code) report({ ok: false, code: outcome.code });
}
