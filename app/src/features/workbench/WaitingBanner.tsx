import { t } from "nsh/i18n";
import { computed } from "nsh";
import { allThreads, approvalsFor, descendantsOf, hasApproval, isOnline } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { activeSideChat, openSideChat } from "../../shared/panes";
import { isSideChat } from "./actions";

type Waiting = { thread: ThreadView; question: boolean };

function waitingLabel(waiting: Waiting): string {
  const side = isSideChat(waiting.thread);
  const title = waiting.thread.title || (side ? t("sideChat.untitled") : t("chip.subagent"));
  if (waiting.question) return side ? t("waiting.sideChatInput", { title }) : t("waiting.subagentInput", { title });
  return side ? t("waiting.sideChat", { title }) : t("waiting.subagent", { title });
}

export function WaitingBanner() {
  const waiting = computed((): Waiting | undefined => {
    const thread = currentThread();
    if (!thread || thread.archived || thread.pendingRequest || thread.waitingOnUser || !isOnline(thread.envId)) return undefined;
    const open = activeSideChat()?.threadId;
    const docked = approvalsFor(thread.threadId, thread.envId)[0]?.threadId;
    for (const child of descendantsOf(thread, allThreads())) {
      if (child.archived || child.threadId === open || child.threadId === docked) continue;
      if (hasApproval(child)) return { thread: child, question: false };
      if (child.pendingRequest === "question") return { thread: child, question: true };
      if (child.waitingOnUser) return { thread: child, question: false };
    }
    return undefined;
  });
  const thread = () => currentThread();
  return (
    <NoticeSlot when={waiting()} identity={thread()?.threadId}>
      {(entry) => (
        <Notice
          glyph="focus"
          title={waitingLabel(entry())}
          trailing={entry().question ? t("waiting.openQuestion") : t("waiting.open")}
          label={entry().question ? t("waiting.openQuestion") : t("waiting.open")}
          testID="child-waiting"
          onPress={() => openSideChat(entry().thread.threadId, entry().thread.envId)}
        />
      )}
    </NoticeSlot>
  );
}
