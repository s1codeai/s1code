import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import { latestWrite, loadStored, writeStored } from "../lib/persisted";
import { composerDrafts } from "../store/threads";
import type { AttachmentPosition, AttachmentReason, AttachmentView, AttachOutcome, ThreadRef, UploadView } from "../store/types";
import { pressedSlot } from "../ui/failure";
import { failureText } from "./failures";
import { report } from "./feedback";
import { logShownFailure } from "../lib/problems";

const draftRevision = signal(0);
const attachmentRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";

export type DraftsProblem = "unavailable" | "partial" | "saveFailed";

const problem = signal<DraftsProblem | null>(null);

export const draftsProblem = () => problem();

export function dismissDraftsProblem() {
  if (problem() === "partial") problem.set(null);
}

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
    problem.set("unavailable");
    return;
  }
  savingDrafts = true;
  problem.set(result === "partial" ? "partial" : null);
  refreshDrafts(true);
}

function saveFailed(error?: unknown) {
  logShownFailure("Could not save composer drafts", error ?? "");
  problem.set("saveFailed");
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
    if (problem() === "saveFailed") problem.set(null);
  });
}

export function followMovedDrafts() {
  if (composerDrafts.followMoves()) draftsChanged();
}

export function draftOf(target: DraftTarget | string): string {
  draftRevision();
  const key = typeof target === "string" ? target : keyOf(target);
  return key ? composerDrafts.text(key) : "";
}

export function draftReferenceOffsets(target: DraftTarget | string, text: string): ReadonlySet<number> {
  const key = typeof target === "string" ? target : keyOf(target);
  return new Set(key ? composerDrafts.referenceOffsets(key, text) : []);
}

export type AttachmentEdit = { positions: AttachmentPosition[]; removed: string[] };

export function setDraft(target: DraftTarget | string, text: string, edit?: AttachmentEdit) {
  const key = typeof target === "string" ? target : keyOf(target);
  if (!key) return;
  if (edit) composerDrafts.editAttachments(key, edit.positions, edit.removed);
  composerDrafts.setText(key, text);
  if (!text) dropRefusals(key);
  draftsChanged(!text || edit !== undefined);
}

export function appendDraftContext(target: ThreadRef | string, record: object) {
  const link = composerDrafts.addContext(typeof target === "string" ? target : composerDrafts.key(target.envId, target.threadId), record);
  if (link == null) return false;
  draftsChanged();
  return true;
}

export type DraftPlace = { envId: string; draftKey: string };
export const draftPlace = ({ envId, threadId }: ThreadRef): DraftPlace => ({ envId, draftKey: composerDrafts.key(envId, threadId) });

const focusKey = (target: DraftTarget | string) => typeof target === "string" ? target : keyOf(target);

export const draftFocusRequested = (target: DraftTarget | string) => {
  const key = focusKey(target);
  return key !== null && draftFocus() === key;
};
export const requestDraftFocus = (target: ThreadRef | string) => draftFocus.set(focusKey(target));

export function takeDraftFocus(target: DraftTarget | string): boolean {
  const key = focusKey(target);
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

export const rejectionText = (refusal: { name: string; reason: AttachmentReason }) => rejections[refusal.reason](refusal.name);

export function uploadFailure(upload: UploadView, name: string): string {
  return upload.reason ? rejections[upload.reason](name) : failureText(upload.code);
}

export type AttachmentRefusal = { id: number; name: string; text: () => string };

const refusals = signal<Readonly<Record<string, AttachmentRefusal[]>>>({});
let refusalId = 0;

export function refusedAttachments(key: string | null | undefined): AttachmentRefusal[] {
  return key ? refusals()[key] ?? [] : [];
}

function dropRefusals(key: string) {
  if (!(key in refusals())) return;
  refusals.update(({ [key]: _, ...rest }) => rest);
}

export function dismissRefusal(key: string, id: number) {
  const left = refusedAttachments(key).filter((entry) => entry.id !== id);
  if (left.length) refusals.update((current) => ({ ...current, [key]: left }));
  else dropRefusals(key);
}

export function rejectAttachment(key: string, reason: AttachmentReason, name: string) {
  refusalId += 1;
  const entry = { id: refusalId, name, text: () => rejections[reason](name) };
  refusals.update((current) => ({ ...current, [key]: [...(current[key] ?? []), entry] }));
}

export function attachToDraft(key: string, outcomes: readonly AttachOutcome[], insert: (added: string[]) => void, slot = pressedSlot()) {
  dropRefusals(key);
  for (const outcome of outcomes) {
    const added = outcome.ids.filter((id) => id !== null);
    if (added.length) {
      insert(added);
      draftsChanged();
    }
    for (const rejected of outcome.rejected) rejectAttachment(key, rejected.reason, rejected.name);
    if (outcome.code) report({ ok: false, code: outcome.code }, failureText, slot);
  }
}
