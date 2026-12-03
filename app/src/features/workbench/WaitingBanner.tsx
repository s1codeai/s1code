import { View } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, approvals, approvalsFor, currentThread } from "../../store/client";
import { composerOverhang } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { activeSideChat, openSideChat } from "../shell/state";
import { isSideChat } from "./actions";

export function WaitingBanner() {
  const waiting = () => {
    const thread = currentThread();
    if (!thread) return undefined;
    const open = activeSideChat()?.threadId;
    const docked = approvalsFor(thread.threadId)[0]?.threadId;
    return allThreads().find(
      (child) =>
        child.parentThreadId === thread.threadId &&
        child.envId === thread.envId &&
        child.threadId !== open &&
        child.threadId !== docked &&
        approvals().some((approval) => approval.threadId === child.threadId && approval.envId === child.envId),
    );
  };
  return (
    <If when={waiting()}>
      {(child) => (
        <View class="w-full pb-2" style={{ paddingHorizontal: composerOverhang }}>
        <Pressable shape="row" label={t("waiting.open")} testID="child-waiting" onPress={() => openSideChat(child().threadId, child().envId)}>
          <View class="h-8 w-full flex-row items-center gap-2 rounded-(--radius-row) bg-surface-2 px-3">
            <View class="size-1.5 rounded-full bg-focus" />
            <Txt size="small" tone="2" lines={1} grow>
              {isSideChat(child()) ? t("waiting.sideChat", { title: child().title || t("sideChat.untitled") }) : t("waiting.subagent", { title: child().title || t("chip.subagent") })}
            </Txt>
            <Txt size="small" tone="1" hoverTone="1">
              {t("waiting.open")}
            </Txt>
          </View>
        </Pressable>
        </View>
      )}
    </If>
  );
}
