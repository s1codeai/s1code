import { signal, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { draftPlace } from "../../shared/drafts";
import { copyFeedback, report } from "../../shared/feedback";
import { showsOwnPage } from "../../shared/panes";
import { projectOf, threadKey } from "../../store/session";
import { currentThread } from "../../store/selection";
import { pressedSlot } from "../../ui/failure";
import { ResultPane, type ResultQuote } from "../../ui/Result";
import { composerCatalog, ThreadCatalog } from "../composer/catalog";
import { isSideChat, launcherBlocked, sideChatTarget } from "../workbench/actions";
import { appendQuote } from "./quote";
import { attachImage, quoteImage } from "./quoteImage";
import { ThreadScopeContext } from "./scope";
import { ResultJump, type Destination } from "./resultNavigation";

function withImage({ value, materialize }: ResultQuote, attach: (src: string) => void) {
  if (!materialize) return attach(value);
  const slot = pressedSlot();
  void materialize().then(attach, () => report({ ok: false }, () => t("files.readFailed"), slot));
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
  const quote = (result: ResultQuote) => {
    const { itemId, title, value, format } = result;
    const target = scope.selection();
    if (!target || !value.trim()) return report({ ok: false, code: "invalidParams" });
    if (itemId && !scope.item(itemId)) return report({ ok: false, code: "unknownThread" });
    if (!quotable()) return;
    if (format === "image") return withImage(result, (src) => quoteImage(target, title, src));
    appendQuote(draftPlace(target), { itemId, title, value, format });
  };
  const besides = () => scope.role === "main" && !isSideChat(currentThread()) && launcherBlocked("side") === null;
  const aside = (result: ResultQuote) => {
    const threadId = scope.threadId() ?? undefined;
    const place = sideChatTarget();
    if (!place) return;
    if (result.format === "image") return withImage(result, (src) => attachImage(place, place.agentId, result.title, src));
    appendQuote(place, { ...result, threadId });
  };
  return (
    <ResultPane scope={props.hidden ? "" : key()} copier={copyFeedback} popup={scope.role === "main" && showsOwnPage()} quote={quotable() ? quote : undefined} aside={besides() ? aside : undefined}>
      <ResultJump.Provider value={destination}>
        <ThreadCatalog.Provider value={catalog}>{props.children}</ThreadCatalog.Provider>
      </ResultJump.Provider>
    </ResultPane>
  );
}
