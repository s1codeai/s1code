import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, openThread, threads, type ThreadView } from "../../store/client";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { agentName } from "../shell/names";
import { pinChild, pinnedChild, unpinChild } from "../shell/state";

function children(): ThreadView[] {
  const parent = currentThread();
  if (!parent) return [];
  return threads().filter((thread) => thread.parentThreadId === parent.threadId);
}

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

function ChildRow(props: { thread: ThreadView }) {
  const pinned = () => pinnedChild()?.threadId === props.thread.threadId;
  return (
    <View testID={`child-${props.thread.threadId}`} class="border-b border-line-1 py-2">
      <View class="min-w-0 flex-row items-center gap-2">
        <Txt lines={1} shrink grow testID={`child-title-${props.thread.threadId}`}>
          {props.thread.title || t("thread.untitled")}
        </Txt>
        <Txt size="small" tone="4" tabular>
          {statusText(props.thread)}
        </Txt>
      </View>
      <View class="mt-0.5 flex-row items-center gap-2">
        <Txt size="small" tone="4" lines={1} grow>
          {agentName(props.thread.agentId)}
        </Txt>
        <Pressable
          shape="inline"
          label={t("subagents.open")}
          testID={`child-open-${props.thread.threadId}`}
          onPress={() => openThread(props.thread.threadId, props.thread.envId)}
        >
          <Txt size="small" tone="3" hoverTone="1">
            {t("subagents.open")}
          </Txt>
        </Pressable>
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
    </View>
  );
}

export function SubagentsPanel() {
  return (
    <View testID="subagents-panel" class="w-full p-3">
      <If
        when={children().length > 0}
        else={
          <Txt tone="3" size="small" testID="subagents-empty">
            {t("workbench.noSubagents")}
          </Txt>
        }
      >
        <Each of={children()} key={(thread) => thread.threadId}>
          {(thread) => <ChildRow thread={thread()} />}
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
