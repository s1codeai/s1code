import { signal, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { appendDraftContext, requestDraftFocus } from "../../shared/drafts";
import { copyText, report } from "../../shared/feedback";
import { isOnline, projectOf, threadKey } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import { ResultPane, type ResultQuote } from "../../ui/Result";
import { showToast } from "../../ui/Toast";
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

export function ThreadResults(props: { children: JSX.Element }) {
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
  const quote = ({ itemId, title, value, format }: ResultQuote) => {
    const target = scope.selection();
    if (!target || !value.trim()) return report({ ok: false, code: "invalidParams" });
    if (itemId && !scope.item(itemId)) return report({ ok: false, code: "unknownThread" });
    const thread = scope.thread();
    if (!thread || thread.archived || thread.pendingRequest === "question") {
      showToast(() => t("result.draftUnavailable"), { tone: "error" });
      return;
    }
    if (format === "image") return quoteImage(target, title, value);
    if (isOnline(target.envId) && !composerDrafts.supportsResult(target.envId)) {
      return report({ ok: false, code: "resultContextUnsupported" });
    }
    const text = resultExcerpt(value, format);
    const titleLine = title.replace(/\s+/g, " ").trim();
    const label = titleLine.length > 80 ? "…" + titleLine.slice(-79).replace(/^[\uDC00-\uDFFF]/, "") : titleLine;
    const added = appendDraftContext(target, { kind: "result", version: 1, contextId: "", label, itemId, format, text });
    if (!added) return report({ ok: false, code: "invalidParams" });
    if (text !== value) showToast(() => t("result.shortened"), { key: "result-shortened" });
    requestDraftFocus(target);
  };
  return (
    <ResultPane scope={key()} copy={copyText} quote={quote}>
      <ResultJump.Provider value={destination}>
        <ThreadCatalog.Provider value={catalog}>{props.children}</ThreadCatalog.Provider>
      </ResultJump.Provider>
    </ResultPane>
  );
}
