import { t } from "nsh/i18n";
import { rememberRecent } from "../../lib/collections";
import { attachToDraft, draftAttachments, draftOf, rejectAttachment, requestDraftFocus, threadDraftKey } from "../../shared/drafts";
import { agentOf, threadOf } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ThreadRef } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { quotedFile } from "../composer/quotedFile";

const quoted = new Map<string, string>();

export function quoteImage(thread: ThreadRef, name: string, src: string): void {
  const { threadId, envId } = thread;
  const target = threadOf(threadId, envId);
  const key = threadDraftKey(thread);
  if (!target || !key || target.archived || target.pendingRequest === "question") {
    showToast(() => t("result.draftUnavailable"), { tone: "error" });
    return;
  }
  if (!agentOf(target.agentId, envId)?.capabilities.attachments) return rejectAttachment("unsupportedByAgent", name);
  const file = quotedFile(name, src);
  if ("reason" in file) {
    if (file.reason === "unsupportedType") {
      showToast(() => t("result.imageUnsupported"), { tone: "error" });
      return;
    }
    return rejectAttachment(file.reason, file.name);
  }
  const digest = crypto.createHash("sha256").update(file.data).digest("hex");
  const current = draftAttachments(key);
  if (current.some(({ id }) => quoted.get(id) === digest)) {
    requestDraftFocus(thread);
    return;
  }
  const result = composerDrafts.attachData({ envId, key, allowFiles: false }, [file]);
  attachToDraft(result, (added) => {
    const end = draftOf(key).length;
    const positions = current.map(({ id, offset }) => ({ id, offset: offset ?? end }));
    for (const id of added) {
      rememberRecent(quoted, id, digest, 256);
      positions.push({ id, offset: end });
    }
    composerDrafts.editAttachments(key, positions, []);
    requestDraftFocus(thread);
  });
}
