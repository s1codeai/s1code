import { View } from "nsh";
import { t } from "nsh/i18n";
import { approvals, approvalsFor, descendantsOf } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { composerOverhang } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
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
  const waiting = (): Waiting | undefined => {
    const thread = currentThread();
    if (!thread || thread.pendingRequest) return undefined;
    const open = activeSideChat()?.threadId;
    const docked = approvalsFor(thread.threadId)[0]?.threadId;
    for (const child of descendantsOf(thread.threadId, thread.envId)) {
      if (child.threadId === open || child.threadId === docked) continue;
      const approval = approvals().some((entry) => entry.threadId === child.threadId && entry.envId === child.envId);
      if (approval) return { thread: child, question: false };
      if (child.pendingRequest === "question") return { thread: child, question: true };
    }
    return undefined;
  };
  return (
    <If when={waiting()}>
      {(entry) => (
        <View class="w-full pb-2" style={{ paddingHorizontal: composerOverhang }}>
        <Pressable
          shape="row"
          label={entry().question ? t("waiting.openQuestion") : t("waiting.open")}
          testID="child-waiting"
          onPress={() => openSideChat(entry().thread.threadId, entry().thread.envId)}
        >
          <View class="h-8 w-full flex-row items-center gap-2 rounded-(--radius-row) bg-surface-2 px-3">
            <View class="size-1.5 rounded-full bg-focus" />
            <Txt size="small" tone="2" lines={1} grow>
              {waitingLabel(entry())}
            </Txt>
            <Txt size="small" tone="1" hoverTone="1">
              {entry().question ? t("waiting.openQuestion") : t("waiting.open")}
            </Txt>
          </View>
        </Pressable>
        </View>
      )}
    </If>
  );
}
