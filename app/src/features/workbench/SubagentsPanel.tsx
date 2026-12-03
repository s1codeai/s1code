import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThread, item, openThread, threads, type ItemView, type ThreadView } from "../../store/client";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { agentName } from "../shell/names";
import { closeWorkbench, pinChild, pinnedChild, unpinChild } from "../shell/state";
import { childFor } from "../thread/describe";
import { isDelegation } from "../thread/rows";
import { SubagentRow } from "../thread/Subagents";

function statusText(thread: ThreadView): string {
  switch (thread.status) {
    case "running":
      return t("delegation.running");
    case "waitingApproval":
      return t("delegation.waiting");
    case "completed":
      return t("delegation.completed");
    case "failed":
      return t("delegation.failed");
    case "interrupted":
      return t("delegation.interrupted");
    case "cancelled":
      return t("delegation.stopped");
    default:
      return "";
  }
}

function PinControl(props: { thread: ThreadView }) {
  const pinned = () => pinnedChild()?.threadId === props.thread.threadId;
  return (
    <View class="flex-row justify-end pb-1">
      <Pressable
        shape="inline"
        label={pinned() ? t("subagents.unpin") : t("subagents.pin")}
        testID={`child-pin-${props.thread.threadId}`}
        onPress={() => (pinned() ? unpinChild() : pinChild(props.thread))}
      >
        <Txt size="small" tone="3" hoverTone="1">
          {pinned() ? t("subagents.unpin") : t("subagents.pin")}
        </Txt>
      </Pressable>
    </View>
  );
}

export function SubagentsPanel() {
  const values = () => currentItemIds().map((id) => item(id)).filter((value): value is ItemView => isDelegation(value));
  const children = () => {
    const parent = currentThread();
    if (!parent) return [];
    const shown = new Set(values().map((value) => value.childThreadId));
    return threads().filter((thread) => thread.parentThreadId === parent.threadId && !shown.has(thread.threadId));
  };
  return (
    <View testID="subagents-panel" class="w-full px-4 py-2">
      <If
        when={values().length > 0 || children().length > 0}
        else={
          <View class="items-center p-4">
            <Txt tone="3" size="small" testID="subagents-empty">
              {t("workbench.noSubagents")}
            </Txt>
          </View>
        }
      >
        <Each of={values()} key={(value) => value.itemId}>
          {(value) => {
            const child = () => childFor(value());
            return (
              <View class="border-b border-line-1 py-1">
                <SubagentRow value={value()} onNavigate={closeWorkbench} />
                <If when={child()}>{(found) => <PinControl thread={found()} />}</If>
              </View>
            );
          }}
        </Each>
        <Each of={children()} key={(thread) => thread.threadId}>
          {(thread) => (
            <View class="border-b border-line-1 py-1">
              <SubagentRow thread={thread()} onNavigate={closeWorkbench} />
              <PinControl thread={thread()} />
            </View>
          )}
        </Each>
      </If>
    </View>
  );
}

function summaryText(thread: ThreadView): string {
  const agent = agentName(thread.agentId);
  const status = statusText(thread);
  return status ? t("subagents.summary", { agent, status }) : agent;
}

export function PinnedChild() {
  const child = () => pinnedChild();
  return (
    <View testID="pinned-child" class="w-full">
      <If
        when={child()}
        else={
          <View class="p-3">
            <Txt tone="3" size="small">
              {t("workbench.noSubagents")}
            </Txt>
          </View>
        }
      >
        {(thread) => (
          <View class="w-full gap-2 p-3">
            <View class="flex-row items-center gap-2">
              <Txt weight="medium" lines={1} grow>
                {thread().title || t("thread.untitled")}
              </Txt>
              <Txt size="small" tone="4">
                {t("subagents.readOnly")}
              </Txt>
            </View>
            <Txt size="small" tone="4">
              {summaryText(thread())}
            </Txt>
            <View class="flex-row items-center gap-3">
              <Pressable
                shape="inline"
                label={t("subagents.open")}
                testID="pinned-child-open"
                onPress={() => openThread(thread().threadId, thread().envId)}
              >
                <Txt size="small" tone="3" hoverTone="1">
                  {t("subagents.open")}
                </Txt>
              </Pressable>
              <Pressable
                shape="inline"
                label={t("subagents.unpin")}
                testID="pinned-child-unpin"
                onPress={unpinChild}
              >
                <Txt size="small" tone="3" hoverTone="1">
                  {t("subagents.unpin")}
                </Txt>
              </Pressable>
            </View>
          </View>
        )}
      </If>
    </View>
  );
}
