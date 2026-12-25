import { signal, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { appendDraftContext, requestDraftFocus } from "../../shared/drafts";
import { copyFeedback, report } from "../../shared/feedback";
import { isOnline, projectOf, threadKey } from "../../store/session";
import type { ThreadRef } from "../../store/types";
import { composerDrafts } from "../../store/threads";
import { pressedSlot } from "../../ui/failure";
import { ResultPane, type ResultQuote } from "../../ui/Result";
import { composerCatalog, ThreadCatalog } from "../composer/catalog";
import { quoteImage } from "./quoteImage";
import { ThreadScopeContext } from "./scope";
import { ResultJump, type Destination } from "./resultNavigation";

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

export function appendQuote(target: ThreadRef, { itemId, threadId, title, value, format }: ResultQuote) {
  if (isOnline(target.envId) && !composerDrafts.supportsResult(target.envId)) {
    return report({ ok: false, code: "resultContextUnsupported" });
  }
  const text = resultExcerpt(value, format);
  const titleLine = title.replace(/\s+/g, " ").trim();
  const label = titleLine.length > 80 ? "…" + titleLine.slice(-79).replace(/^[\uDC00-\uDFFF]/, "") : titleLine;
  const added = appendDraftContext(target, { kind: "result", version: 1, contextId: "", label, threadId, itemId, format, text });
  if (!added) return report({ ok: false, code: "invalidParams" });
  requestDraftFocus(target);
}

export function ThreadResults(props: { hidden?: boolean; children: JSX.Element }) {
  const scope = ThreadScopeContext();
  const destination = signal<Destination | null>(null);
  const catalog = composerCatalog(() => ({
    project: projectOf(scope.thread()),
    threadId: scope.threadId(),
    agentId: scope.thread()?.agentId,
  }));
  const key = () => {
    const target = scope.selection();
    return target ? threadKey(target) : "";
  };
  const quotable = () => {
    const thread = scope.thread();
    return thread !== undefined && !thread.archived && thread.pendingRequest !== "question";
  };
  const quote = ({ itemId, title, value, format, materialize }: ResultQuote) => {
    const target = scope.selection();
    if (!target || !value.trim()) return report({ ok: false, code: "invalidParams" });
    if (itemId && !scope.item(itemId)) return report({ ok: false, code: "unknownThread" });
    if (!quotable()) return;
    if (format === "image") {
      if (!materialize) return quoteImage(target, title, value);
      const slot = pressedSlot();
      void materialize().then(
        (src) => quoteImage(target, title, src),
        () => slot?.show(() => t("files.readFailed")),
      );
      return;
    }
    appendQuote(target, { itemId, title, value, format });
  };
  return (
    <ResultPane scope={props.hidden ? "" : key()} copier={copyFeedback} quote={quotable() ? quote : undefined}>
      <ResultJump.Provider value={destination}>
        <ThreadCatalog.Provider value={catalog}>{props.children}</ThreadCatalog.Provider>
      </ResultJump.Provider>
    </ResultPane>
  );
}
