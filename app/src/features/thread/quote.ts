import { t } from "nsh/i18n";
import { appendDraftContext, requestDraftFocus, type DraftPlace } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ResultQuote } from "../../ui/Result";

const MAX_SNAPSHOT = 16_000;

export function resultExcerpt(value: string, format: ResultQuote["format"]) {
  if (value.length <= MAX_SNAPSHOT) return value;
  const marker = t("result.truncated");
  const keep = MAX_SNAPSHOT - marker.length - 1;
  if (format === "output") {
    const tail = value.slice(-keep).replace(/^[\uDC00-\uDFFF]/, "");
    return marker + "\n" + tail.replace(/^[^\n]{0,256}\n/, "");
  }
  const head = value.slice(0, keep).replace(/[\uD800-\uDBFF]$/, "");
  return head.replace(/\n[^\n]{0,256}$/, "") + "\n" + marker;
}

export function selectionTitle(value: string) {
  const line = value.replace(/\s+/g, " ").trim();
  return line.length > 48 ? line.slice(0, 47).replace(/[\uD800-\uDBFF]$/, "") + "…" : line;
}

export function appendQuote({ envId, draftKey }: DraftPlace, { itemId, threadId, title, value, format }: ResultQuote) {
  if (isOnline(envId) && !composerDrafts.supportsResult(envId)) {
    return report({ ok: false, code: "resultContextUnsupported" });
  }
  const text = resultExcerpt(value, format);
  const titleLine = title.replace(/\s+/g, " ").trim();
  const label = titleLine.length > 80 ? "…" + titleLine.slice(-79).replace(/^[\uDC00-\uDFFF]/, "") : titleLine;
  const added = appendDraftContext(draftKey, { kind: "result", version: 1, contextId: "", label, threadId, itemId, format, text });
  if (!added) return report({ ok: false, code: "invalidParams" });
  requestDraftFocus(draftKey);
}
