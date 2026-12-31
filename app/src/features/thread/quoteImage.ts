import { t } from "nsh/i18n";
import { rememberRecent } from "../../lib/collections";
import { attachToDraft, draftAttachments, draftOf, draftPlace, rejectAttachment, requestDraftFocus, type DraftPlace } from "../../shared/drafts";
import { agentOf, threadOf } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ThreadRef } from "../../store/types";
import { report } from "../../shared/feedback";
import { quotedFile } from "../composer/quotedFile";

const quoted = new Map<string, string>();

export function quoteImage(thread: ThreadRef, name: string, src: string): void {
  const target = threadOf(thread.threadId, thread.envId);
  if (!target || target.archived || target.pendingRequest === "question") return;
  attachImage(draftPlace(thread), target.agentId, name, src);
}

export function attachImage({ envId, draftKey: key }: DraftPlace, agentId: string, name: string, src: string): void {
  if (!agentOf(agentId, envId)?.capabilities.attachments) return rejectAttachment(key, "unsupportedByAgent", name);
  const file = quotedFile(name, src);
  if ("reason" in file) {
    if (file.reason === "unsupportedType") return report({ ok: false }, () => t("result.imageUnsupported"));
    return rejectAttachment(key, file.reason, file.name);
  }
  const digest = crypto.createHash("sha256").update(file.data).digest("hex");
  const current = draftAttachments(key);
  if (current.some(({ id }) => quoted.get(id) === digest)) {
    requestDraftFocus(key);
    return;
  }
  const result = composerDrafts.attachData({ envId, key, allowFiles: false }, [file]);
  attachToDraft(key, [result], (added) => {
    const end = draftOf(key).length;
    const positions = current.map(({ id, offset }) => ({ id, offset: offset ?? end }));
    for (const id of added) {
      rememberRecent(quoted, id, digest, 256);
      positions.push({ id, offset: end });
    }
    composerDrafts.editAttachments(key, positions, []);
    requestDraftFocus(key);
  });
}
